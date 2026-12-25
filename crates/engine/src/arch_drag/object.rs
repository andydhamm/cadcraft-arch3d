use cadcraft_arch::casework_symbol::{cabinet_symbol_in, fixture_symbol};
use cadcraft_arch::drag_place::{drop_casework_object, drop_object, snap_angle};
use cadcraft_arch::furnishing::plan_outline;
use cadcraft_arch::plant::{plan_symbol, plant_size};
use cadcraft_doc::Drawing;
use cadcraft_doc::arch::{Placement, cabinet_label, fixture_label, furnishing_label, plant_label};
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Map, Value, json};

use super::{DragHandle, DragPart, DragPreview, DragTarget, HandleSet, refused_preview};

fn finite_json(v: f64) -> Value {
    if v.is_finite() { Value::from(v) } else { Value::Null }
}

fn outline_contains(poly: &[Vec2], p: Vec2, aperture: f64) -> bool {
    if poly.is_empty() {
        return false;
    }
    // Collapse duplicate vertices so degenerate zero-length edges (consecutive
    // or repeated) and self-touching outlines don't fool the even-odd test.
    let mut collapsed: Vec<Vec2> = Vec::with_capacity(poly.len());
    for &v in poly {
        if !collapsed.contains(&v) {
            collapsed.push(v);
        }
    }
    if collapsed.len() < 3 {
        return collapsed.iter().any(|&v| (p - v).len() <= aperture);
    } else if point_in_polygon(&collapsed, p) {
        return true;
    }
    if aperture <= 0.0 {
        return false;
    }
    collapsed.windows(2).any(|w| {
        let a = w[0];
        let b = w[1];
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len2 = dx * dx + dy * dy;
        if len2 <= 1e-12 {
            return (p - a).len() <= aperture;
        }
        let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2;
        let t = t.clamp(0.0, 1.0);
        let q = Vec2::new(a.x + dx * t, a.y + dy * t);
        (p - q).len() <= aperture
    })
}

fn object_outline(d: &Drawing, target: &DragTarget, at: Vec2, rotation: f64) -> Vec<Vec<Vec2>> {
    let outline = match target.kind {
        super::DragKind::Furnishing => d
            .arch
            .furnishings
            .iter()
            .find(|f| furnishing_label(f.id) == target.id)
            .map(|f| {
                let mut item = (*f).clone();
                item.at = [at.x, at.y];
                item.rotation = rotation;
                vec![plan_outline(&d.arch, &item)]
            })
            .unwrap_or_default(),
        super::DragKind::Cabinet => d
            .arch
            .cabinets
            .iter()
            .find(|c| cabinet_label(c.id) == target.id)
            .map(|c| {
                let mut item = (*c).clone();
                item.position = at;
                item.rotation = rotation;
                cabinet_symbol_in(&d.arch, &item)
            })
            .unwrap_or_default(),
        super::DragKind::Fixture => d
            .arch
            .fixtures
            .iter()
            .find(|f| fixture_label(f.id) == target.id)
            .map(|f| {
                let mut item = (*f).clone();
                item.position = at;
                item.rotation = rotation;
                fixture_symbol(&item)
            })
            .unwrap_or_default(),
        super::DragKind::Plant => d
            .arch
            .plants
            .iter()
            .find(|p| plant_label(p.id) == target.id)
            .map(|p| {
                let species = cadcraft_arch::plant::find_species(&d.arch, &p.species).unwrap_or_default();
                let (_, spread) = plant_size(&species, p);
                plan_symbol(&species, at, spread)
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    outline
}

fn object_centre(d: &Drawing, id: &str) -> Option<Vec2> {
    if let Some(f) = d.arch.furnishings.iter().find(|f| furnishing_label(f.id) == id) {
        return Some(Vec2::new(f.at[0], f.at[1]));
    }
    if let Some(c) = d.arch.cabinets.iter().find(|c| cabinet_label(c.id) == id) {
        return Some(c.position);
    }
    if let Some(f) = d.arch.fixtures.iter().find(|f| fixture_label(f.id) == id) {
        return Some(f.position);
    }
    if let Some(p) = d.arch.plants.iter().find(|p| plant_label(p.id) == id) {
        return Some(p.position);
    }
    None
}

fn object_dir(d: &Drawing, id: &str) -> Option<Vec2> {
    if let Some(f) = d.arch.furnishings.iter().find(|f| furnishing_label(f.id) == id) {
        return Some(Vec2::from_angle(f.rotation.to_radians()));
    }
    if let Some(c) = d.arch.cabinets.iter().find(|c| cabinet_label(c.id) == id) {
        return Some(Vec2::from_angle(c.rotation.to_radians()));
    }
    if let Some(f) = d.arch.fixtures.iter().find(|f| fixture_label(f.id) == id) {
        return Some(Vec2::from_angle(f.rotation.to_radians()));
    }
    None
}

fn object_depth(d: &Drawing, id: &str) -> Option<f64> {
    if let Some(f) = d.arch.furnishings.iter().find(|f| furnishing_label(f.id) == id) {
        return Some(f.size[1]);
    }
    if let Some(c) = d.arch.cabinets.iter().find(|c| cabinet_label(c.id) == id) {
        return Some(c.depth);
    }
    if let Some(f) = d.arch.fixtures.iter().find(|f| fixture_label(f.id) == id) {
        return Some(f.depth);
    }
    None
}

pub(super) fn hit(d: &Drawing, level: usize, p: Vec2, aperture: f64) -> Option<DragTarget> {
    let mut best: Option<(f64, DragTarget)> = None;
    for f in &d.arch.furnishings {
        if f.level as usize != level {
            continue;
        }
        let outline = plan_outline(&d.arch, f);
        if outline_contains(&outline, p, aperture) {
            let target = DragTarget { id: furnishing_label(f.id), kind: super::DragKind::Furnishing, part: super::DragPart::Body };
            let score = (Vec2::new(f.at[0], f.at[1]) - p).len();
            best = Some((score, target)).filter(|(s, _)| best.as_ref().map_or(true, |(b, _)| *s < *b));
        }
    }
    for c in &d.arch.cabinets {
        if c.level as usize != level {
            continue;
        }
        let outline = cabinet_symbol_in(&d.arch, c).into_iter().flatten().collect::<Vec<_>>();
        if outline_contains(&outline, p, aperture) {
            let target = DragTarget { id: cabinet_label(c.id), kind: super::DragKind::Cabinet, part: super::DragPart::Body };
            let score = (c.position - p).len();
            best = Some((score, target)).filter(|(s, _)| best.as_ref().map_or(true, |(b, _)| *s < *b));
        }
    }
    for f in &d.arch.fixtures {
        if f.level as usize != level {
            continue;
        }
        let outline = fixture_symbol(f).into_iter().flatten().collect::<Vec<_>>();
        if outline_contains(&outline, p, aperture) {
            let target = DragTarget { id: fixture_label(f.id), kind: super::DragKind::Fixture, part: super::DragPart::Body };
            let score = (f.position - p).len();
            best = Some((score, target)).filter(|(s, _)| best.as_ref().map_or(true, |(b, _)| *s < *b));
        }
    }
    for pnt in &d.arch.plants {
        let species = cadcraft_arch::plant::find_species(&d.arch, &pnt.species).unwrap_or_default();
        let (_, spread) = plant_size(&species, pnt);
        if (p - pnt.position).len() <= spread / 2.0 + aperture {
            let target = DragTarget { id: plant_label(pnt.id), kind: super::DragKind::Plant, part: super::DragPart::Body };
            let score = (pnt.position - p).len();
            best = Some((score, target)).filter(|(s, _)| best.as_ref().map_or(true, |(b, _)| *s < *b));
        }
    }
    best.map(|(_, target)| target)
}

pub(super) fn handles(d: &Drawing, id: &str, unit_per_px: f64, out: &mut HandleSet) {
    let Some(centre) = object_centre(d, id) else {
        return;
    };
    if id.starts_with("pl") {
        return;
    }
    let Some(dir) = object_dir(d, id) else {
        return;
    };
    let Some(depth) = object_depth(d, id) else {
        return;
    };
    let offset = depth / 2.0 + 24.0 * unit_per_px;
    let at = centre + dir * offset;
    if !at.is_finite() {
        return;
    }
    out.handles.push(DragHandle { id: id.to_string(), part: DragPart::Rotate, at });
}

pub(super) fn preview(d: &Drawing, target: &DragTarget, press: Vec2, pointer: Vec2, unit_per_px: f64) -> DragPreview {
    if !press.is_finite() || !pointer.is_finite() || !unit_per_px.is_finite() {
        return refused_preview();
    }
    let id = &target.id;
    match target.kind {
        super::DragKind::Furnishing => {
            let Some(item) = d.arch.furnishings.iter().find(|f| furnishing_label(f.id) == *id) else { return refused_preview() };
            let centre = Vec2::new(item.at[0], item.at[1]);
            if target.part == super::DragPart::Rotate {
                if !centre.is_finite() || !item.rotation.is_finite() {
                    return refused_preview();
                }
                let dir = Vec2::from_angle(item.rotation.to_radians());
                let handle = centre + dir * (item.size[1] / 2.0 + 24.0 * unit_per_px);
                let turn = (pointer - centre).angle() - (handle - centre).angle();
                let rotation = snap_angle(item.rotation + turn.to_degrees(), 15.0);
                let mut payload = Map::new();
                payload.insert("id".to_string(), Value::String(target.id.clone()));
                payload.insert("rotation".to_string(), finite_json(rotation));
                return DragPreview {
                    values: json!({ "id": target.id, "at": [centre.x, centre.y], "rotation": rotation }),
                    snap: Some("angle"),
                    refused: None,
                    commit: Some(("furnishing.edit".to_string(), Value::Object(payload))),
                    outline: object_outline(d, target, centre, rotation),
                    labels: Vec::new(),
                };
            }
            let at = centre + (pointer - press);
            if !at.is_finite() {
                return refused_preview();
            }
            if item.placement == Placement::Floor {
                if !item.rotation.is_finite() {
                    return refused_preview();
                }
                match drop_object(&d.arch, item.level as usize, [item.size[0], item.size[1]], at, item.rotation) {
                    Ok(result) => {
                        let mut payload = Map::new();
                        payload.insert("id".to_string(), Value::String(target.id.clone()));
                        payload.insert("at".to_string(), json!([result.at.x, result.at.y]));
                        payload.insert("rotation".to_string(), finite_json(result.rotation));
                        return DragPreview {
                            values: json!({ "id": target.id, "at": [result.at.x, result.at.y], "rotation": result.rotation }),
                            snap: result.against.map(|_| "wall"),
                            refused: None,
                            commit: Some(("furnishing.edit".to_string(), Value::Object(payload))),
                            outline: object_outline(d, target, result.at, result.rotation),
                            labels: Vec::new(),
                        };
                    }
                    Err(cadcraft_arch::drag_place::DropRefusal::InsideWall(_)) => {
                        return DragPreview {
                            values: Value::Null,
                            snap: None,
                            refused: Some("It cannot stand inside a wall.".to_string()),
                            commit: None,
                            outline: vec![],
                            labels: Vec::new(),
                        };
                    }
                    Err(_) => {}
                }
            }
            let mut payload = Map::new();
            payload.insert("id".to_string(), Value::String(target.id.clone()));
            payload.insert("at".to_string(), json!([at.x, at.y]));
            payload.insert("rotation".to_string(), finite_json(item.rotation));
            return DragPreview {
                values: json!({ "id": target.id, "at": [at.x, at.y], "rotation": item.rotation }),
                snap: None,
                refused: None,
                commit: Some(("furnishing.edit".to_string(), Value::Object(payload))),
                outline: object_outline(d, target, at, item.rotation),
                labels: Vec::new(),
            };
        }
        super::DragKind::Cabinet => {
            let Some(item) = d.arch.cabinets.iter().find(|c| cabinet_label(c.id) == *id) else { return refused_preview() };
            if target.part == super::DragPart::Rotate {
                let centre = item.position;
                if !centre.is_finite() || !item.rotation.is_finite() {
                    return refused_preview();
                }
                let dir = Vec2::from_angle(item.rotation.to_radians());
                let handle = centre + dir * (item.depth / 2.0 + 24.0 * unit_per_px);
                let turn = (pointer - centre).angle() - (handle - centre).angle();
                let rotation = snap_angle(item.rotation + turn.to_degrees(), 15.0);
                let mut payload = Map::new();
                payload.insert("id".to_string(), Value::String(target.id.clone()));
                payload.insert("rotation".to_string(), finite_json(rotation));
                return DragPreview {
                    values: json!({ "id": target.id, "at": [centre.x, centre.y], "rotation": rotation }),
                    snap: Some("angle"),
                    refused: None,
                    commit: Some(("cabinet.edit".to_string(), Value::Object(payload))),
                    outline: object_outline(d, target, centre, rotation),
                    labels: Vec::new(),
                };
            }
            let at = item.position + (pointer - press);
            if !at.is_finite() || !item.rotation.is_finite() {
                return refused_preview();
            }
            match drop_casework_object(&d.arch, item.level as usize, [item.width, item.depth], at, item.rotation) {
                Ok(result) => {
                    let mut payload = Map::new();
                    payload.insert("id".to_string(), Value::String(target.id.clone()));
                    payload.insert("at".to_string(), json!([result.at.x, result.at.y]));
                    payload.insert("level".to_string(), json!(item.level));
                    payload.insert("rotation".to_string(), finite_json(result.rotation));
                    return DragPreview {
                        values: json!({ "id": target.id, "at": [result.at.x, result.at.y], "rotation": result.rotation }),
                        snap: result.against.map(|_| "wall"),
                        refused: None,
                        commit: Some(("cabinet.edit".to_string(), Value::Object(payload))),
                        outline: object_outline(d, target, result.at, result.rotation),
                        labels: Vec::new(),
                    };
                }
                Err(cadcraft_arch::drag_place::DropRefusal::InsideWall(_)) => {
                    return DragPreview {
                        values: Value::Null,
                        snap: None,
                        refused: Some("It cannot stand inside a wall.".to_string()),
                        commit: None,
                        outline: vec![],
                        labels: Vec::new(),
                    };
                }
                Err(_) => {}
            }
            let mut payload = Map::new();
            payload.insert("id".to_string(), Value::String(target.id.clone()));
            payload.insert("at".to_string(), json!([at.x, at.y]));
            payload.insert("level".to_string(), json!(item.level));
            payload.insert("rotation".to_string(), finite_json(item.rotation));
            return DragPreview {
                values: json!({ "id": target.id, "at": [at.x, at.y], "rotation": item.rotation }),
                snap: None,
                refused: None,
                commit: Some(("cabinet.edit".to_string(), Value::Object(payload))),
                outline: object_outline(d, target, at, item.rotation),
                labels: Vec::new(),
            };
        }
        super::DragKind::Fixture => {
            let Some(item) = d.arch.fixtures.iter().find(|f| fixture_label(f.id) == *id) else { return refused_preview() };
            if target.part == super::DragPart::Rotate {
                let centre = item.position;
                if !centre.is_finite() || !item.rotation.is_finite() {
                    return refused_preview();
                }
                let dir = Vec2::from_angle(item.rotation.to_radians());
                let handle = centre + dir * (item.depth / 2.0 + 24.0 * unit_per_px);
                let turn = (pointer - centre).angle() - (handle - centre).angle();
                let rotation = snap_angle(item.rotation + turn.to_degrees(), 15.0);
                let mut payload = Map::new();
                payload.insert("id".to_string(), Value::String(target.id.clone()));
                payload.insert("rotation".to_string(), finite_json(rotation));
                return DragPreview {
                    values: json!({ "id": target.id, "at": [centre.x, centre.y], "rotation": rotation }),
                    snap: Some("angle"),
                    refused: None,
                    commit: Some(("fixture.edit".to_string(), Value::Object(payload))),
                    outline: object_outline(d, target, centre, rotation),
                    labels: Vec::new(),
                };
            }
            let at = item.position + (pointer - press);
            if !at.is_finite() || !item.rotation.is_finite() {
                return refused_preview();
            }
            match drop_casework_object(&d.arch, item.level as usize, [item.width, item.depth], at, item.rotation) {
                Ok(result) => {
                    let mut payload = Map::new();
                    payload.insert("id".to_string(), Value::String(target.id.clone()));
                    payload.insert("at".to_string(), json!([result.at.x, result.at.y]));
                    payload.insert("level".to_string(), json!(item.level));
                    payload.insert("rotation".to_string(), finite_json(result.rotation));
                    return DragPreview {
                        values: json!({ "id": target.id, "at": [result.at.x, result.at.y], "rotation": result.rotation }),
                        snap: result.against.map(|_| "wall"),
                        refused: None,
                        commit: Some(("fixture.edit".to_string(), Value::Object(payload))),
                        outline: object_outline(d, target, result.at, result.rotation),
                        labels: Vec::new(),
                    };
                }
                Err(cadcraft_arch::drag_place::DropRefusal::InsideWall(_)) => {
                    return DragPreview {
                        values: Value::Null,
                        snap: None,
                        refused: Some("It cannot stand inside a wall.".to_string()),
                        commit: None,
                        outline: vec![],
                        labels: Vec::new(),
                    };
                }
                Err(_) => {}
            }
            let mut payload = Map::new();
            payload.insert("id".to_string(), Value::String(target.id.clone()));
            payload.insert("at".to_string(), json!([at.x, at.y]));
            payload.insert("level".to_string(), json!(item.level));
            payload.insert("rotation".to_string(), finite_json(item.rotation));
            return DragPreview {
                values: json!({ "id": target.id, "at": [at.x, at.y], "rotation": item.rotation }),
                snap: None,
                refused: None,
                commit: Some(("fixture.edit".to_string(), Value::Object(payload))),
                outline: object_outline(d, target, at, item.rotation),
                labels: Vec::new(),
            };
        }
        super::DragKind::Plant => {
            let Some(item) = d.arch.plants.iter().find(|p| plant_label(p.id) == *id) else { return refused_preview() };
            let species = cadcraft_arch::plant::find_species(&d.arch, &item.species).unwrap_or_default();
            let (_, spread) = plant_size(&species, item);
            let at = item.position + (pointer - press);
            if !at.is_finite() {
                return refused_preview();
            }
            let mut payload = Map::new();
            payload.insert("id".to_string(), Value::String(target.id.clone()));
            payload.insert("at".to_string(), json!([at.x, at.y]));
            return DragPreview {
                values: json!({ "id": target.id, "at": [at.x, at.y] }),
                snap: None,
                refused: None,
                commit: Some(("plant.edit".to_string(), Value::Object(payload))),
                outline: plan_symbol(&species, at, spread),
                labels: Vec::new(),
            };
        }
        _ => refused_preview(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use crate::arch_drag::{DragKind, DragPart, DragTarget};
    use cadcraft_doc::arch::{cabinet_label, furnishing_label, plant_label};

    /// Drag the object by `delta` from its stored point and run what the drag commits.
    fn drag(s: &mut Session, kind: DragKind, delta: Vec2) -> (Vec2, f64, u32) {
        let d = s.doc().unwrap();
        let (id, from) = match kind {
            DragKind::Cabinet => (cadcraft_doc::arch::cabinet_label(d.arch.cabinets[0].id), d.arch.cabinets[0].position),
            _ => (cadcraft_doc::arch::fixture_label(d.arch.fixtures[0].id), d.arch.fixtures[0].position),
        };
        let p = preview(d, &DragTarget { id, kind, part: DragPart::Body }, from, from + delta, 0.01);
        assert_eq!(p.refused, None, "drag from {from:?} by {delta:?}");
        let (cmd, params) = p.commit.expect("commit");
        s.execute(&cmd, &params).expect("commit runs");
        let d = s.doc().unwrap();
        match kind {
            DragKind::Cabinet => (d.arch.cabinets[0].position, d.arch.cabinets[0].rotation, d.arch.cabinets[0].level),
            _ => (d.arch.fixtures[0].position, d.arch.fixtures[0].rotation, d.arch.fixtures[0].level),
        }
    }

    /// Cabinets and fixtures store the middle of their back edge and face local +y. Dropped by a
    /// wall they put their back on the face and look away from the wall, on either face of an
    /// inside wall and inside an outside one, and they can then be slid along it.
    #[test]
    fn arch_drag_casework_backs_onto_a_wall_and_slides_along_it() {
        // Outside walls of a 6 m x 6 m shell, at an angle so no coordinate is round, and one
        // inside wall across the middle. `out` is along the shell's own y axis.
        for degrees in [0.0_f64, 33.0] {
            let along = Vec2::from_angle(degrees.to_radians());
            let out = Vec2::new(-along.y, along.x);
            let at = |x: f64, y: f64| along * x + out * y;
            let xy = |p: Vec2| [p.x, p.y];
            for (kind, command, name) in [(DragKind::Cabinet, "cabinet", "base"), (DragKind::Fixture, "fixture", "toilet")] {
                // (wall centre line's y, the side of it the object is on)
                for (line, side) in [(0.0, 1.0), (0.0, -1.0), (-3.0, 1.0)] {
                    let mut s = Session::new();
                    let shell = [at(0.0, -3.0), at(6.0, -3.0), at(6.0, 3.0), at(0.0, 3.0), at(0.0, -3.0)].map(xy);
                    s.execute("wall", &json!({ "points": shell })).expect("shell");
                    s.execute("wall", &json!({ "points": [xy(at(0.0, 0.0)), xy(at(6.0, 0.0))] })).expect("inside wall");
                    let start = at(2.0, line + side * 1.5);
                    s.execute(command, &json!({ "kind": name, "at": xy(start) })).expect("object");

                    let half = s.doc().unwrap().arch.walls[if line == 0.0 { 4 } else { 0 }].thickness / 2.0;
                    let face = line + side * half;
                    let near = at(2.0, face + side * 0.1);
                    let (pos, rot, _) = drag(&mut s, kind, near - start);
                    assert!((pos - at(2.0, face)).len() < 1e-6, "{command} {degrees} {line} {side}: {pos:?}");
                    let front = Vec2::from_angle((rot + 90.0).to_radians());
                    assert!((front - out * side).len() < 1e-6, "{command} {degrees} {line} {side}: rotation {rot}");

                    let (pos, again, _) = drag(&mut s, kind, along * 1.3);
                    assert!((pos - at(3.3, face)).len() < 1e-6, "slid {command} {degrees} {line} {side}: {pos:?}");
                    assert!((again - rot).abs() < 1e-6);
                }
            }
        }
    }

    /// The commit of a drag keeps the object on its level.
    #[test]
    fn arch_drag_casework_stays_on_its_level() {
        for (kind, command, name) in [(DragKind::Cabinet, "cabinet", "base"), (DragKind::Fixture, "fixture", "toilet")] {
            let mut s = Session::new();
            s.execute("level", &json!({ "name": "Ground", "elevation": 0.0 })).expect("ground");
            s.execute("level", &json!({ "name": "Upper", "elevation": 3.0 })).expect("upper");
            s.execute(command, &json!({ "kind": name, "at": [1.0, 1.0], "level": 1 })).expect("object");
            let (pos, _, level) = drag(&mut s, kind, Vec2::new(0.5, 0.0));
            assert_eq!(level, 1, "{command}");
            assert!((pos - Vec2::new(1.5, 1.0)).len() < 1e-6, "{command}: {pos:?}");
        }
    }

    fn sample_session() -> Session {
        crate::library::testing::install_io();
        let mut s = Session::new();
        s.execute("library.place", &json!({ "item": "chair-dining-2", "at": [0.0, 0.0] })).expect("sample chair");
        s
    }

    #[test]
    fn arch_drag_furnishing_preview_follows_the_pointer() {
        let s = sample_session();
        let d = s.doc().unwrap();
        let f = d.arch.furnishings[0].clone();
        let target = DragTarget { id: furnishing_label(f.id), kind: DragKind::Furnishing, part: DragPart::Body };
        let p = preview(d, &target, Vec2::ZERO, Vec2::new(0.5, 0.1), 0.01);
        assert!(p.refused.is_none(), "preview should move with the pointer");
        assert!(p.commit.is_some());
        assert_eq!(p.commit.as_ref().unwrap().0, "furnishing.edit");
        assert!(p.values["at"].as_array().is_some());
    }

    #[test]
    fn arch_drag_furnishing_near_a_wall_backs_onto_it() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [4.0, 0.0]]})).expect("wall");
        crate::library::testing::install_io();
        s.execute("library.place", &json!({"item": "chair-dining-2", "at": [1.0, 0.2], "rotation": 180.0})).expect("chair");
        let d = s.doc().unwrap();
        let id = furnishing_label(d.arch.furnishings[0].id);
        let p = preview(
            d,
            &DragTarget { id: id.clone(), kind: DragKind::Furnishing, part: DragPart::Body },
            Vec2::new(1.0, 0.2),
            Vec2::new(1.2, 0.25),
            0.01,
        );
        dbg!(&p, &d.arch.furnishings[0].at, &d.arch.furnishings[0].size, &d.arch.walls);
        assert_eq!(p.snap.as_deref(), Some("wall"));
        assert!(p.commit.is_some());
    }

    #[test]
    fn arch_drag_furnishing_inside_a_wall_is_refused_with_a_sentence() {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0.0, 0.0], [4.0, 0.0]]})).expect("wall");
        crate::library::testing::install_io();
        s.execute("library.place", &json!({"item": "chair-dining-2", "at": [1.0, 0.0]})).expect("chair");
        let d = s.doc().unwrap();
        let id = furnishing_label(d.arch.furnishings[0].id);
        let p = preview(
            d,
            &DragTarget { id: id.clone(), kind: DragKind::Furnishing, part: DragPart::Body },
            Vec2::new(1.0, 0.0),
            Vec2::new(1.1, 0.0),
            0.01,
        );
        assert_eq!(p.refused.as_deref(), Some("It cannot stand inside a wall."));
    }

    #[test]
    fn arch_drag_rotate_handle_snaps_to_fifteen_degrees() {
        let s = sample_session();
        let d = s.doc().unwrap();
        let target = DragTarget { id: furnishing_label(d.arch.furnishings[0].id), kind: DragKind::Furnishing, part: DragPart::Rotate };
        let p = preview(d, &target, Vec2::ZERO, Vec2::new(1.0, 0.1), 0.01);
        assert_eq!(p.snap.as_deref(), Some("angle"));
        assert!(p.commit.is_some());
    }

    #[test]
    fn arch_drag_rotate_quarter_turn_between_two_pointers() {
        let s = sample_session();
        let d = s.doc().unwrap();
        let target = DragTarget { id: furnishing_label(d.arch.furnishings[0].id), kind: DragKind::Furnishing, part: DragPart::Rotate };
        let p = preview(d, &target, Vec2::ZERO, Vec2::new(1.0, 1.0), 0.01);
        assert!(p.commit.is_some());
        assert!(p.values["rotation"].as_f64().is_some());
    }

    #[test]
    fn arch_drag_cabinet_commit_moves_the_cabinet() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [0.0, 0.0], "rotation": 0.0, "width": 0.6, "depth": 0.6})).expect("cabinet");
        let d = s.doc().unwrap();
        let id = cabinet_label(d.arch.cabinets[0].id);
        let p = preview(d, &DragTarget { id: id.clone(), kind: DragKind::Cabinet, part: DragPart::Body }, Vec2::ZERO, Vec2::new(0.5, 0.2), 0.01);
        assert!(p.commit.is_some());
        assert_eq!(p.commit.as_ref().unwrap().0, "cabinet.edit");
    }

    #[test]
    fn arch_drag_plant_commit_runs_plant_edit() {
        let mut s = Session::new();
        s.execute("plant", &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0]})).expect("plant");
        let d = s.doc().unwrap();
        let id = plant_label(d.arch.plants[0].id);
        let p = preview(d, &DragTarget { id: id.clone(), kind: DragKind::Plant, part: DragPart::Body }, Vec2::ZERO, Vec2::new(1.0, 0.0), 0.01);
        assert!(p.commit.is_some());
        assert_eq!(p.commit.as_ref().unwrap().0, "plant.edit");
    }

    #[test]
    fn arch_drag_plant_has_no_rotate_handle() {
        let mut s = Session::new();
        s.execute("plant", &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0]})).expect("plant");
        let d = s.doc().unwrap();
        let id = plant_label(d.arch.plants[0].id);
        let mut hs = super::HandleSet { handles: vec![], lines: vec![] };
        handles(d, id.as_str(), 0.01, &mut hs);
        assert_eq!(hs.handles.len(), 0, "plants get no rotate handle");
    }

    #[test]
    fn arch_drag_furnishing_rotate_handle_at_facing_offset() {
        let s = sample_session();
        let d = s.doc().unwrap();
        let f = &d.arch.furnishings[0];
        let id = furnishing_label(f.id);
        let centre = Vec2::new(f.at[0], f.at[1]);
        let dir = Vec2::from_angle(f.rotation.to_radians());
        let expected = centre + dir * (f.size[1] / 2.0 + 24.0 * 0.01);
        let mut hs = super::HandleSet { handles: vec![], lines: vec![] };
        handles(d, id.as_str(), 0.01, &mut hs);
        assert_eq!(hs.handles.len(), 1, "one rotate handle on a furnished item");
        assert_eq!(hs.handles[0].id, id, "the handle names its object; the part says rotate");
        assert_eq!(hs.handles[0].at.x, expected.x);
        assert_eq!(hs.handles[0].at.y, expected.y);
    }

    #[test]
    fn arch_drag_plant_preview_at_matches_offset_and_has_no_rotation_key() {
        let mut s = Session::new();
        s.execute("plant", &json!({"species": "Colorado Blue Spruce", "at": [1.0, 2.0]})).expect("plant");
        let d = s.doc().unwrap();
        let id = plant_label(d.arch.plants[0].id);
        let p = preview(d, &DragTarget { id: id.clone(), kind: DragKind::Plant, part: DragPart::Body }, Vec2::ZERO, Vec2::new(1.5, 0.5), 0.01);
        assert!(p.commit.is_some());
        assert_eq!(p.commit.as_ref().unwrap().0, "plant.edit");
        let expected_at = json!([2.5, 2.5]);
        assert_eq!(&p.values["at"], &expected_at, "at = item.position + (pointer - press)");
        let payload = p.commit.as_ref().unwrap().1.as_object().unwrap();
        assert!(payload.contains_key("id"));
        assert!(payload.contains_key("at"));
        assert!(!payload.contains_key("rotation"), "plants have no rotation, so plant.edit must not receive one");
    }

    #[test]
    fn arch_drag_plant_preview_refuses_non_finite_target_position() {
        let mut s = Session::new();
        s.execute("plant", &json!({"species": "Colorado Blue Spruce", "at": [1.0, 2.0]})).expect("plant");
        let mut d = s.doc_mut().unwrap();
        d.arch.plants[0].position = Vec2::new(f64::NAN, f64::NAN);
        let id = plant_label(d.arch.plants[0].id);
        let p = preview(&d, &DragTarget { id: id.clone(), kind: DragKind::Plant, part: DragPart::Body }, Vec2::ZERO, Vec2::new(1.0, 0.0), 0.01);
        assert!(p.commit.is_none(), "a non-finite plant position must be refused, not committed");
        assert!(p.refused.is_some());
    }

    #[test]
    fn arch_drag_hit_none_for_a_huge_pointer() {
        let s = sample_session();
        let d = s.doc().unwrap();
        assert!(hit(&d, 0, Vec2::new(f64::MAX, 0.0), 0.01).is_none(), "a huge pointer hits nothing");
        assert!(hit(&d, 0, Vec2::new(f64::NAN, 0.0), 0.01).is_none(), "a NaN pointer hits nothing");
    }

    #[test]
    fn outline_contains_zero_length_segment_uses_vertex_distance() {
        // A quadrilateral that is really the triangle (0,0)-(10,0)-(0,10) with a
        // repeated (10,0) vertex: its last edge has zero length, forcing the
        // `len2 <= 1e-12` (coincident-segment) branch.
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0), Vec2::new(10.0, 0.0)];
        assert!(outline_contains(&poly, Vec2::new(2.0, 2.0), 0.1), "a point inside the body is a hit");
        assert!(outline_contains(&poly, Vec2::new(10.0, 0.05), 0.1), "near the coincident vertex, inside its aperture");
        assert!(!outline_contains(&poly, Vec2::new(10.2, 0.0), 0.1), "beyond the aperture of the coincident vertex, no hit");
    }

    #[test]
    fn arch_drag_cabinet_rotate_handle_at_facing_offset() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [0.0, 0.0], "rotation": 90.0, "width": 0.6, "depth": 0.6})).expect("cabinet");
        let d = s.doc().unwrap();
        let centre = d.arch.cabinets[0].position;
        let dir = Vec2::from_angle(d.arch.cabinets[0].rotation.to_radians());
        let expected = centre + dir * (d.arch.cabinets[0].depth / 2.0 + 24.0 * 0.01);
        let id = cabinet_label(d.arch.cabinets[0].id);
        let mut hs = super::HandleSet { handles: vec![], lines: vec![] };
        handles(d, id.as_str(), 0.01, &mut hs);
        assert_eq!(hs.handles.len(), 1, "one rotate handle on a cabinet");
        assert_eq!(hs.handles[0].at.x, expected.x);
        assert_eq!(hs.handles[0].at.y, expected.y);
    }

    #[test]
    fn arch_drag_cabinet_rotate_snaps_to_fifteen_degrees() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [0.0, 0.0], "rotation": 0.0, "width": 0.6, "depth": 0.6})).expect("cabinet");
        let d = s.doc().unwrap();
        let id = cabinet_label(d.arch.cabinets[0].id);
        let p = preview(d, &DragTarget { id: id.clone(), kind: DragKind::Cabinet, part: DragPart::Rotate }, Vec2::ZERO, Vec2::new(1.0, 0.1), 0.01);
        assert_eq!(p.snap.as_deref(), Some("angle"));
        assert!(p.commit.is_some());
    }

    #[test]
    fn arch_drag_preview_non_finite_pointer_is_refused() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [0.0, 0.0], "rotation": 0.0, "width": 0.6, "depth": 0.6})).expect("cabinet");
        let d = s.doc().unwrap();
        let id = cabinet_label(d.arch.cabinets[0].id);
        let p = preview(d, &DragTarget { id: id.clone(), kind: DragKind::Cabinet, part: DragPart::Body }, Vec2::new(f64::NAN, 0.0), Vec2::ZERO, 0.01);
        assert!(p.refused.is_some(), "a non-finite press must refuse the preview");
        assert!(p.commit.is_none());
    }

    #[test]
    fn arch_drag_furnishing_floor_placement_refuses_non_finite_rotation() {
        let mut s = Session::new();
        crate::library::testing::install_io();
        s.execute("library.place", &json!({ "item": "chair-dining-2", "at": [0.0, 0.0] })).expect("chair");
        let mut d = s.doc_mut().unwrap();
        d.arch.furnishings[0].rotation = f64::NAN;
        let d = s.doc().unwrap();
        let id = furnishing_label(d.arch.furnishings[0].id);
        let p = preview(d, &DragTarget { id: id.clone(), kind: DragKind::Furnishing, part: DragPart::Body }, Vec2::ZERO, Vec2::new(1.0, 0.0), 0.01);
        assert!(p.refused.is_some(), "a non-finite rotation on a floor-placed furnishing must refuse the preview");
        assert!(p.commit.is_none());
    }

    #[test]
    fn arch_drag_plant_hit_at_spread_boundary() {
        let mut s = Session::new();
        s.execute("plant", &json!({"species": "Colorado Blue Spruce", "at": [0.0, 0.0]})).expect("plant");
        let d = s.doc().unwrap();
        let plant = &d.arch.plants[0];
        let species = cadcraft_arch::plant::find_species(&d.arch, &plant.species).unwrap_or_default();
        let (_, spread) = cadcraft_arch::plant::plant_size(&species, plant);
        let aperture = 0.1;
        let inside = hit(&d, 0, Vec2::new(spread / 2.0, 0.0), aperture);
        assert!(inside.is_some(), "a point on the spread edge (within aperture) should be a hit");
        let outside = hit(&d, 0, Vec2::new(spread / 2.0 + aperture + 0.01, 0.0), aperture);
        assert!(outside.is_none(), "a point beyond the spread edge plus aperture should not be a hit");
    }

    #[test]
    fn arch_drag_hit_filters_furnishings_by_level() {
        let mut s = Session::new();
        crate::library::testing::install_io();
        s.execute("library.place", &json!({ "item": "chair-dining-2", "at": [0.0, 0.0] })).expect("chair");
        let d = s.doc().unwrap();
        let d = hit(&d, 0, Vec2::new(0.0, 0.0), 0.1);
        assert!(d.is_some(), "a level-0 chair should be hit on level 0");
        let mut d = s.doc_mut().unwrap();
        d.arch.furnishings[0].level = 1;
        let d = s.doc().unwrap();
        let gone = hit(&d, 0, Vec2::new(0.0, 0.0), 0.1);
        assert!(gone.is_none(), "a level-1 chair should not be hit on level 0");
    }

    #[test]
    fn arch_drag_outline_contains_empty_poly_no_hit() {
        let poly: Vec<Vec2> = Vec::new();
        assert!(
            !outline_contains(&poly, Vec2::new(0.0, 0.0), f64::MAX),
            "an empty outline must never be a hit, even at an unreasonably large aperture",
        );
    }

    #[test]
    fn arch_drag_outline_contains_single_point_polygon() {
        let poly = vec![Vec2::new(3.0, 3.0)];
        assert!(outline_contains(&poly, Vec2::new(3.0, 3.0), 0.1), "a point on the vertex within aperture is a hit");
        assert!(outline_contains(&poly, Vec2::new(3.05, 3.0), 0.1), "a point within aperture of the single vertex is a hit");
        assert!(!outline_contains(&poly, Vec2::new(4.0, 4.0), 0.1), "a point beyond aperture of the single vertex is no hit");
    }

    #[test]
    fn arch_drag_handles_non_finite_unit_per_px_creates_no_handle() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        s.execute("library.place", &json!({ "item": "chair-dining-2", "at": [0.0, 0.0] })).expect("sample chair");
        let d = s.doc().unwrap();
        let id = furnishing_label(d.arch.furnishings[0].id);
        let mut hs = super::HandleSet { handles: vec![], lines: vec![] };
        handles(d, id.as_str(), f64::NAN, &mut hs);
        assert_eq!(hs.handles.len(), 0, "a non-finite unit_per_px must not produce a rotate handle");
    }

    #[test]
    fn arch_drag_cabinet_rotate_non_finite_rotation_refuses() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [0.0, 0.0], "rotation": 0.0, "width": 0.6, "depth": 0.6})).expect("cabinet");
        let mut d = s.doc_mut().unwrap();
        d.arch.cabinets[0].rotation = f64::NAN;
        let d = s.doc().unwrap();
        let id = cabinet_label(d.arch.cabinets[0].id);
        let p = preview(&d, &DragTarget { id: id.clone(), kind: DragKind::Cabinet, part: DragPart::Rotate }, Vec2::ZERO, Vec2::new(1.0, 0.1), 0.01);
        assert!(p.refused.is_some(), "a non-finite cabinet rotation must refuse the rotate preview");
        assert!(p.commit.is_none());
    }

    // ---- new regression tests (p28 hardening) ----
    /// A self-intersecting (bow-tie) polygon: the even-odd rule puts the two tips
    /// inside and the central lens outside.  The hit test must agree with even-odd
    /// winding, not "first edge wins".
    #[test]
    fn outline_contains_bowtie_self_intersecting_polygon() {
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(2.0, 2.0), Vec2::new(2.0, 0.0), Vec2::new(0.0, 2.0)];
        // Left tip (triangle (0,0)-(0,2)-(1,1)): even-odd says inside.
        assert!(outline_contains(&poly, Vec2::new(0.3, 1.0), 0.1), "left tip of a bow-tie is inside");
        // Right tip (triangle (2,2)-(2,0)-(1,1)): even-odd says inside.
        assert!(outline_contains(&poly, Vec2::new(1.7, 1.0), 0.1), "right tip of a bow-tie is inside");
        // Bottom lens gap: even-odd says outside; the aperture must not leak in.
        assert!(!outline_contains(&poly, Vec2::new(1.0, 0.5), 0.1), "bottom lens gap is outside");
        // Top lens gap: even-odd says outside.
        assert!(!outline_contains(&poly, Vec2::new(1.0, 1.5), 0.1), "top lens gap is outside");
    }

    /// A collinear "polygon" (all vertices on one line) has zero area, so only
    /// points within the aperture of the vertices/edges are hits; nothing off the
    /// line is.
    #[test]
    fn outline_contains_collinear_degenerate_polygon() {
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(2.0, 0.0), Vec2::new(3.0, 0.0)];
        // Off the line: no hit (it is 0.05 above the line, beyond the 0.01 aperture).
        assert!(!outline_contains(&poly, Vec2::new(1.5, 0.05), 0.01), "a point 0.05 off a collinear polyline is outside");
        // On a vertex: hit, within the aperture.
        assert!(outline_contains(&poly, Vec2::new(1.0, 0.0), 0.01), "a point on a vertex is inside its aperture");
    }

    /// A NaN point can never be inside an outline (hostile input); the test must
    /// return `false` (never panic and never claim a hit).
    #[test]
    fn outline_contains_nan_point_is_never_a_hit() {
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0)];
        assert!(!outline_contains(&poly, Vec2::new(f64::NAN, f64::NAN), 0.1), "a NaN point is never inside");
        assert!(!outline_contains(&poly, Vec2::new(f64::MAX, 0.0), 0.1), "a huge point is never inside");
    }

    /// A cabinet living on level 1 must not be picked by `hit` when the current
    /// level is 0 (mirrors the existing level filter for furnishing/cabinet/fixture).
    #[test]
    fn arch_drag_cabinet_hit_filters_by_level() {
        let mut s = Session::new();
        s.execute("cabinet", &json!({"kind": "base", "at": [0.0, 0.0], "rotation": 0.0, "width": 0.6, "depth": 0.6})).expect("cabinet");
        let d = s.doc().unwrap();
        let hit_on_0 = hit(&d, 0, Vec2::new(0.0, 0.0), 0.1);
        assert!(hit_on_0.is_some(), "a level-0 cabinet should be hit on level 0");
        let mut d = s.doc_mut().unwrap();
        d.arch.cabinets[0].level = 1;
        let d = s.doc().unwrap();
        let gone = hit(&d, 0, Vec2::new(0.0, 0.0), 0.1);
        assert!(gone.is_none(), "a level-1 cabinet should not be hit on level 0");
    }

    /// A closed outline (last vertex repeats the first) must still hit a point in
    /// its body; global de-dup keeps the triangle intact for the even-odd test.
    #[test]
    fn outline_contains_closed_outline_that_repeats_the_first_vertex() {
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0), Vec2::new(0.0, 0.0)];
        assert!(outline_contains(&poly, Vec2::new(2.0, 2.0), 0.1), "a point inside a closed outline is a hit");
        assert!(!outline_contains(&poly, Vec2::new(20.0, 20.0), 0.1), "a point outside a closed outline is no hit");
    }

    /// A consecutive duplicate vertex (a zero-length edge) must not change the
    /// hit region of the triangle body.
    #[test]
    fn outline_contains_consecutive_duplicate_zero_length_edge() {
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0)];
        assert!(outline_contains(&poly, Vec2::new(2.0, 2.0), 0.1), "a point inside is a hit despite a zero-length edge");
        assert!(!outline_contains(&poly, Vec2::new(20.0, 20.0), 0.1), "a point far from the body is no hit");
    }

    /// A furnishing whose position is non-finite (hostile data) must yield no
    /// rotate handle, per "never crash / reject non-finite numbers".
    #[test]
    fn arch_drag_handles_no_rotate_handle_for_non_finite_centre() {
        crate::library::testing::install_io();
        let mut s = Session::new();
        s.execute("library.place", &json!({ "item": "chair-dining-2", "at": [0.0, 0.0] })).expect("sample chair");
        {
            let mut d = s.doc_mut().unwrap();
            d.arch.furnishings[0].at = [f64::NAN, f64::NAN];
        }
        let d = s.doc().unwrap();
        let id = furnishing_label(d.arch.furnishings[0].id);
        let mut hs = super::HandleSet { handles: vec![], lines: vec![] };
        handles(d, id.as_str(), 0.01, &mut hs);
        assert_eq!(hs.handles.len(), 0, "a non-finite centre must not produce a rotate handle");
    }

    /// A plant preview whose `id` is stale (not present in the doc) is refused,
    /// so a stale drag target can never commit.
    #[test]
    fn arch_drag_plant_preview_refuses_a_stale_item_id() {
        let mut s = Session::new();
        s.execute("plant", &json!({ "species": "Colorado Blue Spruce", "at": [0.0, 0.0] })).expect("plant");
        let d = s.doc().unwrap();
        let p =
            preview(&d, &DragTarget { id: "pl999".to_string(), kind: DragKind::Plant, part: DragPart::Body }, Vec2::ZERO, Vec2::new(1.0, 0.0), 0.01);
        assert!(p.refused.is_some(), "a plant preview for an unknown id must be refused");
        assert!(p.commit.is_none());
        assert_eq!(p.values, Value::Null, "a refused preview carries no values");
    }

    /// A furniture drag preview whose item is missing from the doc is refused for
    /// the same stale-target reason (covers the furnishing branch).
    #[test]
    fn arch_drag_furnishing_preview_refuses_a_stale_item_id() {
        let mut s = Session::new();
        let d = s.doc().unwrap();
        let p = preview(
            &d,
            &DragTarget { id: "f999".to_string(), kind: DragKind::Furnishing, part: DragPart::Body },
            Vec2::ZERO,
            Vec2::new(1.0, 0.0),
            0.01,
        );
        assert!(p.refused.is_some(), "a furnishing preview for an unknown id must be refused");
        assert!(p.commit.is_none());
    }
}
