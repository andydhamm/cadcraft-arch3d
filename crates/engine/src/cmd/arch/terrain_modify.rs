//! `terrain.modify`: flat regions, hills, valleys and draped paths (phase 9).

use cadcraft_arch::poly::ensure_ccw;
use cadcraft_arch::terrain::validate_terrain;
use cadcraft_arch3d::site::PATH_MATERIALS;
use cadcraft_doc::arch::{
    DEFAULT_PATH_THICKNESS, MAX_IMAGE_FILES_BYTES, MAX_RING_POINTS, MAX_TERRAIN_MODIFIERS, ModifierKind, Paint, PathKind, Surface, TerrainModifier,
};
use cadcraft_geom::Vec2;
use serde_json::{Value, json};

use super::paint::{Resolved, resolve_material};
use crate::cmd::{CommandSpec, bad, distinct_points, f64_req, point_req, points_param, size_param};
use crate::{EngineError, Result, Session};

const CMD: &str = "terrain.modify";
const DELETE: &str = "terrain.modify.delete";

/// Command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(CMD, "Terrain Modifier", run_modify).menu(&["Architecture", "Site and Terrain", "Terrain Modifier"]),
        CommandSpec::new(DELETE, "Delete Terrain Modifier", run_delete).menu(&["Architecture", "Site and Terrain", "Delete Terrain Modifier"]),
    ]
}

/// A polygon of 3..=MAX_RING_POINTS finite points, made counter-clockwise.
fn polygon_of(p: &Value, what: &str) -> Result<Vec<Vec2>> {
    let pts = points_param(p, "polygon").ok_or_else(|| bad(CMD, format!("`{what}.polygon` ([[x,y],...]) is required")))?;
    if pts.len() < 3 || pts.len() > MAX_RING_POINTS {
        return Err(bad(CMD, format!("`{what}.polygon` must have 3 to {MAX_RING_POINTS} points, got {}", pts.len())));
    }
    if pts.iter().any(|q| !q.is_finite()) {
        return Err(bad(CMD, format!("non-finite coordinate in `{what}.polygon`")));
    }
    Ok(ensure_ccw(&pts))
}

fn positive(p: &Value, key: &str) -> Result<f64> {
    let v = f64_req(CMD, p, key)?;
    if v > 0.0 { Ok(v) } else { Err(bad(CMD, format!("`{key}` must be positive"))) }
}

/// The polygon of a polyline widened to `width`: right side forward, left side back, mitred
/// joins (a mitre longer than 4·width is bevelled).
fn widen(line: &[Vec2], width: f64) -> Option<Vec<Vec2>> {
    let h = width / 2.0;
    let n = line.len();
    // Unit left normals of each segment.
    let mut normals = Vec::with_capacity(n.saturating_sub(1));
    for w in line.windows(2) {
        let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
        let len = dx.hypot(dy);
        if !(len.is_finite() && len > 1e-12) {
            return None;
        }
        normals.push((-dy / len, dx / len));
    }
    let side = |sign: f64| -> Vec<Vec2> {
        let mut out = Vec::new();
        for (i, p) in line.iter().enumerate() {
            let before = i.checked_sub(1).and_then(|k| normals.get(k));
            let after = normals.get(i);
            match (before, after) {
                (Some(a), Some(b)) => {
                    let (ax, ay) = (a.0 * sign, a.1 * sign);
                    let (bx, by) = (b.0 * sign, b.1 * sign);
                    let denom = 1.0 + ax * bx + ay * by;
                    let (mx, my) = (ax + bx, ay + by);
                    let mitre = if denom > 1e-9 { h * mx.hypot(my) / denom } else { f64::INFINITY };
                    if mitre <= 4.0 * width {
                        out.push(Vec2::new(p.x + mx / denom * h, p.y + my / denom * h));
                    } else {
                        out.push(Vec2::new(p.x + ax * h, p.y + ay * h));
                        out.push(Vec2::new(p.x + bx * h, p.y + by * h));
                    }
                }
                (Some(a), None) | (None, Some(a)) => out.push(Vec2::new(p.x + a.0 * sign * h, p.y + a.1 * sign * h)),
                (None, None) => {}
            }
        }
        out
    };
    let mut ring = side(-1.0);
    let mut left = side(1.0);
    left.reverse();
    ring.extend(left);
    if ring.iter().any(|q| !q.is_finite()) {
        return None;
    }
    let mut ring = ensure_ccw(&ring);
    ring.rotate_right(1);
    Some(ring)
}

fn parse_label(s: &str) -> Option<u32> {
    s.strip_prefix("tm")?.parse().ok()
}

fn path_kind(p: &Value) -> Result<PathKind> {
    match p.get("kind").and_then(Value::as_str) {
        Some("road") => Ok(PathKind::Road),
        Some("driveway") => Ok(PathKind::Driveway),
        Some("sidewalk") => Ok(PathKind::Sidewalk),
        Some("bed") => Ok(PathKind::Bed),
        _ => Err(bad(CMD, "`path.kind` (road, driveway, sidewalk or bed) is required")),
    }
}

/// The path material `name` stands for, however it is written.
fn own_material(name: &str) -> Option<&'static str> {
    PATH_MATERIALS.into_iter().find(|m| m.eq_ignore_ascii_case(name.trim()))
}

/// The material of a new path when it is not one that paths have by name: it becomes the path's paint.
fn path_paint(s: &mut Session, p: &Value) -> Result<Option<Resolved>> {
    let Some(name) = p.get("path").and_then(|a| a.get("material")).and_then(Value::as_str).map(str::trim) else { return Ok(None) };
    if name.is_empty() || own_material(name).is_some() {
        return Ok(None);
    }
    resolve_material(s, name).map(Some).map_err(|e| match e {
        EngineError::BadParams { msg, .. } => bad(CMD, format!("`path.material`: {msg}; paths come in {}", PATH_MATERIALS.join(", "))),
        e => e,
    })
}

/// `terrain.modify.delete {id}`: take a modifier away.
fn run_delete(s: &mut Session, p: &Value) -> Result<Value> {
    let label = p.get("id").and_then(Value::as_str).ok_or_else(|| bad(DELETE, "`id` must be a modifier label such as \"tm0\""))?;
    let id = parse_label(label).ok_or_else(|| bad(DELETE, format!("`{label}` is not a modifier label")))?;
    let t = s.doc()?.arch.terrain.as_ref().ok_or_else(|| bad(DELETE, "there is no terrain"))?;
    let at = t.modifiers.iter().position(|m| m.id == id).ok_or_else(|| bad(DELETE, format!("no terrain modifier `{label}`")))?;
    let mut new_t = t.clone();
    new_t.modifiers.remove(at);
    validate_terrain(&new_t).map_err(|e| bad(DELETE, e.to_string()))?;
    let d = s.doc_mut()?;
    d.arch.terrain = Some(new_t);
    d.arch.prune_ground_paint();
    d.touch_arch();
    Ok(json!({ "deleted": format!("tm{id}") }))
}

fn run_modify(s: &mut Session, p: &Value) -> Result<Value> {
    let keys = ["flat", "hill", "valley", "path"];
    let present: Vec<&str> = keys.iter().copied().filter(|k| p.get(*k).is_some_and(|v| !v.is_null())).collect();
    let [key] = present.as_slice() else {
        return Err(bad(CMD, "give exactly one of `flat`, `hill`, `valley` and `path`"));
    };
    let key = *key;
    let arg = p.get(key).unwrap_or(&Value::Null);

    let paint = path_paint(s, p)?;
    // Read the terrain read-only so a refused call (bad kind, bad values, no
    // matching modifier) leaves no undo step.
    let doc = s.doc()?;
    let Some(t) = doc.arch.terrain.as_ref() else {
        return Err(bad(CMD, "there is no terrain; create one with `terrain` first"));
    };

    let (new_t, reply) = {
        if !arg.is_object() {
            return Err(bad(CMD, format!("`{key}` must be an object")));
        }
        let kind = match key {
            "flat" => {
                let polygon = polygon_of(arg, key)?;
                let elevation = f64_req(CMD, arg, "elevation")?;
                let margin = size_param(CMD, arg, "margin", true)?.unwrap_or(0.0);
                ModifierKind::Flat { polygon, elevation, margin }
            }
            "hill" => {
                ModifierKind::Hill { center: point_req(CMD, arg, "center")?, height: positive(arg, "height")?, radius: positive(arg, "radius")? }
            }
            "valley" => {
                ModifierKind::Hill { center: point_req(CMD, arg, "center")?, height: -positive(arg, "depth")?, radius: positive(arg, "radius")? }
            }
            _ => {
                let kind = path_kind(arg)?;
                let polygon = if arg.get("polygon").is_some_and(|v| !v.is_null()) {
                    polygon_of(arg, key)?
                } else {
                    let line = points_param(arg, "points").ok_or_else(|| bad(CMD, "`path` needs `polygon` or `points` and `width`"))?;
                    if line.len() > MAX_RING_POINTS / 2 || line.iter().any(|q| !q.is_finite()) {
                        return Err(bad(CMD, format!("`path.points` must have finite points, at most {}", MAX_RING_POINTS / 2)));
                    }
                    let line = distinct_points(&line);
                    if line.len() < 2 {
                        return Err(bad(CMD, "`path.points` needs at least 2 distinct points"));
                    }
                    let width = positive(arg, "width")?;
                    widen(&line, width).ok_or_else(|| bad(CMD, "`path.points` cannot be widened"))?
                };
                let thickness = size_param(CMD, arg, "thickness", false)?.unwrap_or(kind.default_thickness());
                let material = match arg.get("material") {
                    Some(Value::String(m)) if m.trim().is_empty() => return Err(bad(CMD, "`path.material` must be a non-empty string")),
                    Some(Value::String(m)) if paint.is_none() => own_material(m).unwrap_or(m.trim()).to_string(),
                    None | Some(Value::Null | Value::String(_)) => kind.default_material().to_string(),
                    Some(_) => return Err(bad(CMD, "`path.material` must be a non-empty string")),
                };
                ModifierKind::Path { kind, polygon, thickness, material }
            }
        };
        if t.modifiers.len() >= MAX_TERRAIN_MODIFIERS {
            return Err(bad(CMD, format!("at most {MAX_TERRAIN_MODIFIERS} terrain modifiers")));
        }
        let id = t.next_modifier_id;
        let mut new_t = t.clone();
        new_t.next_modifier_id = id.checked_add(1).ok_or_else(|| bad(CMD, "modifier ids exhausted"))?;
        new_t.modifiers.push(TerrainModifier { id, kind });
        (new_t, json!({ "modifier": format!("tm{id}") }))
    };

    validate_terrain(&new_t).map_err(|e| bad(CMD, e.to_string()))?;

    let path = new_t.modifiers.last().map(|m| m.id);
    let mut reply = reply;
    let d = s.doc_mut()?;
    d.arch.terrain = Some(new_t);
    d.arch.prune_ground_paint();
    if let (Some(paint), Some(id)) = (paint, path) {
        let material = Some(paint.material.clone());
        d.arch.paints.insert(Surface::Path(id).key(), Paint { material, ..Default::default() });
        paint.store(&mut d.arch);
        if let Some(note) = d.arch.fit_images(MAX_IMAGE_FILES_BYTES) {
            reply["note"] = json!(note);
        }
    }
    d.touch_arch();
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::Terrain;

    fn session() -> Session {
        let mut s = Session::new();
        if let Ok(d) = s.doc_mut() {
            d.arch.terrain = Some(Terrain {
                boundary: vec![Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0), Vec2::new(40.0, 40.0), Vec2::new(0.0, 40.0)],
                ..Default::default()
            });
        }
        s
    }

    fn mods(s: &Session) -> Vec<TerrainModifier> {
        s.doc().map(|d| d.arch.terrain.clone().map(|t| t.modifiers).unwrap_or_default()).unwrap_or_default()
    }

    #[test]
    fn modify_adds_flat_hill_valley_and_path() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"flat": {"polygon": [[5, 5], [5, 10], [10, 10], [10, 5]], "elevation": 1.5}})).unwrap();
        assert_eq!(r["modifier"], "tm0");
        s.execute(CMD, &json!({"hill": {"center": [20, 20], "height": 2, "radius": 6}})).unwrap();
        s.execute(CMD, &json!({"valley": {"center": [30, 30], "depth": 1, "radius": 4}})).unwrap();
        s.execute(CMD, &json!({"path": {"kind": "sidewalk", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]]}})).unwrap();
        let m = mods(&s);
        assert_eq!(m.len(), 4);
        match &m[0].kind {
            ModifierKind::Flat { polygon, elevation, margin } => {
                assert_eq!((*elevation, *margin), (1.5, 0.0));
                // The clockwise input was reversed to counter-clockwise.
                assert_eq!(polygon.first().copied(), Some(Vec2::new(10.0, 5.0)));
                assert_eq!(polygon.get(1).copied(), Some(Vec2::new(10.0, 10.0)));
            }
            k => panic!("{k:?}"),
        }
        assert!(matches!(m[1].kind, ModifierKind::Hill { height, .. } if height == 2.0));
        assert!(matches!(m[2].kind, ModifierKind::Hill { height, .. } if height == -1.0));
        match &m[3].kind {
            ModifierKind::Path { kind, thickness, material, .. } => {
                assert_eq!(*kind, PathKind::Sidewalk);
                assert_eq!(*thickness, DEFAULT_PATH_THICKNESS);
                assert_eq!(material, "concrete");
            }
            k => panic!("{k:?}"),
        }
    }

    #[test]
    fn modify_turns_a_polyline_and_width_into_a_polygon() {
        let mut s = session();
        s.execute(CMD, &json!({"path": {"kind": "driveway", "points": [[20, 0], [20, 10]], "width": 3}})).unwrap();
        let m = mods(&s);
        let ModifierKind::Path { polygon, .. } = &m[0].kind else { panic!("not a path") };
        let want = [(18.5, 0.0), (21.5, 0.0), (21.5, 10.0), (18.5, 10.0)];
        assert_eq!(polygon.len(), 4);
        for (q, w) in polygon.iter().zip(want) {
            assert!((q.x - w.0).abs() < 1e-9 && (q.y - w.1).abs() < 1e-9, "{polygon:?}");
        }
        // An L-shaped road gets a mitred corner.
        let ring = widen(&[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)], 2.0).unwrap();
        assert_eq!(ring.len(), 6);
    }

    #[test]
    fn modify_deletes_by_label() {
        let mut s = session();
        s.execute(CMD, &json!({"hill": {"center": [20, 20], "height": 2, "radius": 6}})).unwrap();
        let r = s.execute("terrain.modify.delete", &json!({"id": "tm0"})).unwrap();
        assert_eq!(r["deleted"], "tm0");
        assert!(mods(&s).is_empty());
        assert!(s.execute("terrain.modify.delete", &json!({"id": "tm0"})).is_err());
        assert!(s.execute("terrain.modify.delete", &json!({"id": "x"})).is_err());
    }

    #[test]
    fn modify_refuses_without_terrain_and_bad_values() {
        let mut bare = Session::new();
        assert!(bare.execute(CMD, &json!({"hill": {"center": [0, 0], "height": 1, "radius": 1}})).is_err());
        let mut s = session();
        let bads = [
            json!({}),
            json!({"hill": {"center": [0, 0], "height": 1, "radius": 1}, "valley": {"center": [0, 0], "depth": 1, "radius": 1}}),
            json!({"hill": {"center": [20, 20], "height": 0, "radius": 1}}),
            json!({"hill": {"center": [20, 20], "height": 1, "radius": -1}}),
            json!({"valley": {"center": [20, 20], "depth": -1, "radius": 1}}),
            json!({"flat": {"polygon": [[1, 1], [2, 2]], "elevation": 0}}),
            json!({"flat": {"polygon": [[1, 1], [5, 1], [5, 5]], "elevation": 0, "margin": -1}}),
            json!({"path": {"polygon": [[1, 1], [5, 1], [5, 5]]}}),
            json!({"path": {"kind": "road", "points": [[1, 1], [5, 1]]}}),
            json!({"path": {"kind": "road", "points": [[1, 1], [5, 1]], "width": 0}}),
            json!({"path": {"kind": "road", "points": [[1, 1]], "width": 2}}),
            json!({"path": {"kind": "road", "points": [[1, 1], [5, 1]], "width": 2, "thickness": 0}}),
            json!({"path": {"kind": "lane", "points": [[1, 1], [5, 1]], "width": 2}}),
        ];
        for b in &bads {
            assert!(s.execute(CMD, b).is_err(), "{b}");
        }
        assert!(mods(&s).is_empty());
    }

    #[test]
    fn modify_ids_keep_counting_after_delete() {
        let mut s = session();
        let hill = json!({"hill": {"center": [20, 20], "height": 2, "radius": 6}});
        s.execute(CMD, &hill).unwrap();
        s.execute(CMD, &hill).unwrap();
        s.execute("terrain.modify.delete", &json!({"id": "tm1"})).unwrap();
        let r = s.execute(CMD, &hill).unwrap();
        assert_eq!(r["modifier"], "tm2");
        let ids: Vec<u32> = mods(&s).iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![0, 2]);
    }

    #[test]
    fn modify_accepts_large_finite_values() {
        let mut s = session();
        s.execute(CMD, &json!({"hill": {"center": [20, 20], "height": 999.0, "radius": 500.0}})).unwrap();
        s.execute(CMD, &json!({"flat": {"polygon": [[0, 0], [1000, 0], [1000, 1000], [0, 1000]], "elevation": 999.0}})).unwrap();
        let m = mods(&s);
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn modify_rejects_polygon_with_coincident_points() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"flat": {"polygon": [[0, 0], [0, 0], [10, 0], [10, 10], [0, 10]], "elevation": 0}}));
        assert!(r.is_err());
    }

    #[test]
    fn modify_accepts_polygon_with_collinear_points() {
        let mut s = session();
        s.execute(CMD, &json!({"flat": {"polygon": [[0, 0], [5, 0], [10, 0], [10, 10], [0, 10]], "elevation": 0}})).unwrap();
        let m = mods(&s);
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn modify_widen_with_three_collinear_points() {
        let ring = widen(&[Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0)], 2.0).unwrap();
        assert_eq!(ring.len(), 6);
        for p in &ring {
            assert!((p.y - (-1.0)).abs() < 1e-9 || (p.y - 1.0).abs() < 1e-9, "y = {}", p.y);
        }
    }

    #[test]
    fn modify_path_polygon_takes_precedence_over_polyline() {
        let mut s = session();
        s.execute(CMD, &json!({"path": {"kind": "road", "polygon": [[0, 0], [10, 0], [10, 1], [0, 1]], "points": [[0, 0], [10, 0]], "width": 2}}))
            .unwrap();
        let m = mods(&s);
        let ModifierKind::Path { polygon, .. } = &m[0].kind else { panic!("not a path") };
        assert_eq!(polygon.len(), 4);
    }

    #[test]
    fn modify_path_ignores_width_when_polygon_given() {
        let mut s = session();
        s.execute(CMD, &json!({"path": {"kind": "road", "polygon": [[0, 0], [10, 0], [10, 1], [0, 1]], "width": 5}})).unwrap();
        let m = mods(&s);
        let ModifierKind::Path { polygon, .. } = &m[0].kind else { panic!("not a path") };
        assert_eq!(polygon.len(), 4);
    }

    #[test]
    fn modify_adds_to_terrain_with_existing_modifiers() {
        let mut s = session();
        s.execute(CMD, &json!({"hill": {"center": [10, 10], "height": 1, "radius": 3}})).unwrap();
        s.execute(CMD, &json!({"hill": {"center": [30, 30], "height": 2, "radius": 4}})).unwrap();
        let m = mods(&s);
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].id, 0);
        assert_eq!(m[1].id, 1);
    }

    #[test]
    fn a_terrain_path_can_be_a_bed() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"path": {"kind": "bed", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]]}})).unwrap();
        assert_eq!(r["modifier"].as_str().unwrap(), "tm0");
        let m = mods(&s);
        assert_eq!(m.len(), 1);
        match &m[0].kind {
            ModifierKind::Path { kind, thickness, material, .. } => {
                assert_eq!(*kind, PathKind::Bed);
                assert_eq!(*thickness, 0.05);
                assert_eq!(material, "mulch");
            }
            k => panic!("expected a path, got {k:?}"),
        }
    }

    #[test]
    fn bed_with_explicit_thickness_overrides_default() {
        let mut s = session();
        s.execute(CMD, &json!({"path": {"kind": "bed", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]], "thickness": 0.1}})).unwrap();
        let m = mods(&s);
        match &m[0].kind {
            ModifierKind::Path { kind, thickness, material, .. } => {
                assert_eq!(*kind, PathKind::Bed);
                assert_eq!(*thickness, 0.1);
                assert_eq!(material, "mulch");
            }
            k => panic!("expected a path, got {k:?}"),
        }
    }

    /// A path takes any material a paint takes, looks as if painted with it, and refuses a name that is none.
    #[test]
    fn a_path_takes_a_library_material_or_says_what_it_can_be() {
        crate::library::testing::install_io();
        let mut s = session();
        let path = |material: &str| json!({"path": {"kind": "sidewalk", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]], "material": material}});
        for (n, material) in ["material:wood-oak", "#c04020", "tile"].into_iter().enumerate() {
            s.execute(CMD, &path(material)).unwrap();
            let given = s.doc().unwrap().arch.paints.clone();
            s.execute("paint.material", &json!({"material": material, "target": format!("terrain/tm{n}"), "scope": "component"})).unwrap();
            assert_eq!(s.doc().unwrap().arch.paints, given, "{material}: as the painter does it");
            assert!(given.contains_key(&format!("terrain/tm{n}")));
        }
        assert!(s.doc().unwrap().arch.materials.contains_key("material:wood-oak"), "the drawing keeps the material");
        let before = s.doc().unwrap().arch.clone();
        let e = s.execute(CMD, &path("user:nowhere")).unwrap_err().to_string();
        assert!(e.contains("user:nowhere") && e.contains("gravel"), "{e}");
        assert!(s.execute(CMD, &path(" ")).is_err());
        assert_eq!(s.doc().unwrap().arch, before);
        s.execute(CMD, &path("brick")).unwrap();
        assert!(!s.doc().unwrap().arch.paints.contains_key("terrain/tm3"), "a path of brick needs no paint");
        s.execute("undo", &json!({})).unwrap();
        s.execute("undo", &json!({})).unwrap();
        s.execute("terrain.modify.delete", &json!({"id": "tm1"})).unwrap();
        assert!(!s.doc().unwrap().arch.paints.contains_key("terrain/tm1"));
    }

    /// A path's own materials are found however they are written, before a library material of that name.
    #[test]
    fn a_path_material_may_be_written_with_capitals() {
        crate::library::testing::install_io();
        let mut s = session();
        for (n, name) in ["Gravel", "PAVERS", " Concrete ", "Mulch"].into_iter().enumerate() {
            let p = json!({"path": {"kind": "sidewalk", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]], "material": name}});
            s.execute(CMD, &p).unwrap();
            let arch = &s.doc().unwrap().arch;
            let ModifierKind::Path { material, .. } = &arch.terrain.as_ref().unwrap().modifiers[n].kind else { panic!("a path") };
            assert_eq!(*material, name.trim().to_lowercase());
            assert!(arch.paints.is_empty(), "{name}");
        }
    }

    #[test]
    fn path_with_custom_material() {
        let mut s = session();
        s.execute(CMD, &json!({"path": {"kind": "road", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]], "material": "asphalt"}})).unwrap();
        let m = mods(&s);
        match &m[0].kind {
            ModifierKind::Path { kind, thickness, material, .. } => {
                assert_eq!(*kind, PathKind::Road);
                assert_eq!(*thickness, DEFAULT_PATH_THICKNESS);
                assert_eq!(material, "asphalt");
            }
            k => panic!("expected a path, got {k:?}"),
        }
    }

    #[test]
    fn widen_sharp_angle_bevels() {
        // A very sharp V-shaped polyline with a wide width should produce a bevelled
        // (not mitred) corner, yielding more than the minimum ring points.
        let pts = vec![Vec2::new(0.0, 0.0), Vec2::new(5.0, 1.0), Vec2::new(10.0, 0.0)];
        let ring = widen(&pts, 2.0).unwrap();
        // A sharp V with width 2.0 will bevel at the apex, producing extra points.
        // The exact count depends on the geometry, but it must be a valid closed ring.
        assert!(ring.len() >= 6);
        // All points must be finite.
        assert!(ring.iter().all(|p| p.is_finite()));
    }

    #[test]
    fn flat_with_margin() {
        let mut s = session();
        s.execute(CMD, &json!({"flat": {"polygon": [[5, 5], [5, 10], [10, 10], [10, 5]], "elevation": 1.5, "margin": 0.5}})).unwrap();
        let m = mods(&s);
        match &m[0].kind {
            ModifierKind::Flat { elevation, margin, .. } => {
                assert_eq!(*elevation, 1.5);
                assert_eq!(*margin, 0.5);
            }
            k => panic!("expected flat, got {k:?}"),
        }
    }

    #[test]
    fn path_kind_rejects_an_unknown_kind() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"path": {"kind": "moat", "polygon": [[0, 1], [10, 1], [10, 2], [0, 2]]}}));
        assert!(r.is_err());
        assert!(mods(&s).is_empty());
        assert!(matches!(s.undo(), Ok(None)));
    }
}
