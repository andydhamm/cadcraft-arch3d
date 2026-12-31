//! The meshes of a window box: the planter under the sill, its brackets, and its
//! plants. The box's back stands on the wall's outside face, its top at the sill's
//! underside. Brackets are two under 1.5 m, three over. The plants are copies of
//! one library model, placed as furnishings would be but owned by the window: they
//! stand in the box, feet 3 cm under the rim, and go with it.

use cadcraft_arch::window_box::{span, top};
use cadcraft_doc::arch::{Furnishing, Opening, Side, Wall};
use cadcraft_geom::Vec2;

use crate::boards::named;
use crate::mesh::Mesh;
use crate::shutters::Place;

/// How far a plant's feet stand under the box's rim (m).
const SOIL: f64 = 0.03;
/// The size a plant is scaled to in the box (m): narrow enough to stay in the box's depth.
const PLANT_SIZE: [f64; 3] = [0.13, 0.13, 0.26];
/// How far a plant stands from the box's ends (m).
const PLANT_MARGIN: f64 = 0.07;

/// The meshes of `o`'s window box, one for the box, one for its brackets and one
/// per part of each plant. Empty when the window has no box or the numbers do
/// not make one.
pub(crate) fn meshes(model: &cadcraft_doc::ArchModel, o: &Opening, wall: &Wall, (base, _top): (f64, f64), place: &Place) -> Vec<Mesh> {
    let Some(b) = &o.window_box else { return Vec::new() };
    let Some((u0, u1)) = span(o) else { return Vec::new() };
    let dir = wall.end - wall.start;
    if dir.len() < 1e-9 || !dir.is_finite() {
        return Vec::new();
    }
    let dir = dir.normalized();
    let depth = b.effective_depth();
    let height = b.effective_height();
    let z1 = base + top(o, place.outer);
    let z0 = z1 - height;
    if !(height > 0.01 && depth > 0.01 && z1 - z0 > 0.01 && place.face.is_finite()) {
        return Vec::new();
    }
    let sign = if place.outer == Side::Left { 1.0 } else { -1.0 };
    let frame = Frame { wall, dir };
    let centre = sign * (place.face + depth / 2.0);
    // A box without a material of its own is wood, so it stands out from the wall; a
    // material set on the box wins.
    let material = b.material.as_deref().or(Some(cadcraft_arch::window_box::DEFAULT_MATERIAL));
    let mat = |part: &str| named(&format!("window-box{part}"), material);
    let mut out = Vec::new();
    let mut r#box = Mesh::new(&mat(""), o.id);
    frame.push_box(&mut r#box, (u0, u1), centre, (z0, z1), depth);
    out.push(r#box);
    let mut brackets = Mesh::new(&mat("-bracket"), o.id);
    let count = if u1 - u0 > 1.5 { 3 } else { 2 };
    for k in 1..=count {
        let u = u0 + (u1 - u0) * k as f64 / (count as f64 + 1.0);
        // A leg from the box's bottom down 0.12, and a foot from the wall's face
        // to the box's front third, both 0.015 thick.
        frame.push_box(&mut brackets, (u - 0.02, u + 0.02), centre, (z0 - 0.12, z0), 0.015);
        frame.push_box(&mut brackets, (u - 0.02, u + 0.02), sign * (place.face + depth / 3.0), (z0 - 0.135, z0 - 0.12), depth * 0.66);
    }
    if !brackets.indices.is_empty() {
        out.push(brackets);
    }
    if let Some(plants) = &b.plants {
        out.extend(plant_meshes(model, o, wall, place, (u0, u1), z1 - SOIL));
    }
    out.retain(|m| !m.positions.is_empty());
    out
}

/// One plant per slot along the box, scaled to [`PLANT_SIZE`] and standing on the
/// soil at `soil_z`, as a furnishing of the window's level would be placed.
fn plant_meshes(model: &cadcraft_doc::ArchModel, o: &Opening, wall: &Wall, place: &Place, (u0, u1): (f64, f64), soil_z: f64) -> Vec<Mesh> {
    let Some(plants) = &o.window_box.as_ref().and_then(|b| b.plants.as_ref()) else { return Vec::new() };
    if plants.symbol.is_empty() || plants.count == 0 {
        return Vec::new();
    }
    let level = crate::level_for(model, wall.base_level).elevation;
    if !level.is_finite() || !soil_z.is_finite() {
        return Vec::new();
    }
    let dir = wall.end - wall.start;
    if dir.len() < 1e-9 {
        return Vec::new();
    }
    let dir = dir.normalized();
    let normal = dir.perp();
    let sign = if place.outer == Side::Left { 1.0 } else { -1.0 };
    let depth = o.window_box.as_ref().map_or(0.2, |b| b.effective_depth());
    let across = sign * (place.face + depth / 2.0);
    let rotation = dir.y.atan2(dir.x).to_degrees();
    let usable = (u1 - u0).max(0.0) - 2.0 * PLANT_MARGIN;
    if usable < PLANT_SIZE[0] {
        return Vec::new();
    }
    let shared = crate::furnishing::Shared::default();
    let mut out = Vec::new();
    for k in 0..plants.count {
        let u = if plants.count == 1 { (u0 + u1) / 2.0 } else { u0 + PLANT_MARGIN + usable * k as f64 / (plants.count as f64 - 1.0) };
        let at = wall.start + dir * u + normal * across;
        let f = Furnishing {
            id: o.id,
            item: plants.item.clone(),
            symbol: plants.symbol.clone(),
            level: wall.base_level,
            at: [at.x, at.y],
            rotation,
            elevation: soil_z - level,
            size: PLANT_SIZE,
            ..Default::default()
        };
        out.extend(crate::furnishing::meshes_with(model, &f, None, &shared));
    }
    out
}

/// The wall's line, for placing boxes along it.
struct Frame<'a> {
    wall: &'a Wall,
    dir: cadcraft_geom::Vec2,
}

impl Frame<'_> {
    /// Add the box over `u` (along the wall from its start) and `z`, `depth` thick
    /// round `off` (signed, from the centre line to its left) to `mesh`.
    fn push_box(&self, mesh: &mut Mesh, u: (f64, f64), off: f64, z: (f64, f64), depth: f64) {
        if depth <= 0.0 || u.1 - u.0 < 1e-9 || z.1 - z.0 < 1e-9 {
            return;
        }
        let normal = self.dir.perp();
        let a = self.wall.start + self.dir * u.0 + normal * off;
        let b = self.wall.start + self.dir * u.1 + normal * off;
        let half = depth / 2.0;
        let p0 = a + normal * half;
        let p1 = a - normal * half;
        let p2 = b - normal * half;
        let p3 = b + normal * half;
        if [p0, p1, p2, p3].iter().all(|p| p.is_finite()) {
            mesh.push_prism(&[p0, p1, p2, p3], z.0, z.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::{ArchModel, Opening, Wall, WindowBox};
    use cadcraft_geom::Vec2;

    fn model() -> (ArchModel, Opening) {
        let mut m = ArchModel::default();
        let host = m.push_wall(Wall { height: 2.7, ..Wall::new(Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2) });
        let o = Opening {
            id: cadcraft_doc::ArchId(0),
            host,
            offset: 5.0,
            width: 1.2,
            height: 1.2,
            sill: 0.9,
            kind: cadcraft_doc::arch::OpeningKind::Window,
            casing_sides: cadcraft_doc::arch::OpeningSides::NONE,
            window_box: Some(WindowBox::default()),
            ..Opening::default()
        };
        (m, o)
    }

    #[test]
    fn the_default_box_stands_under_the_sill_on_the_face() {
        let (m, o) = model();
        let out = meshes(&m, &o, &m.walls[0], (0.0, 2.7), &Place { outer: Side::Right, face: 0.1 });
        assert_eq!(out.len(), 2, "the box and its brackets: {:?}", out.iter().map(|x| x.material.as_str()).collect::<Vec<_>>());
        let b = out[0].bounds();
        assert!((b.min[0] - 4.37).abs() < 1e-5 && (b.max[0] - 5.63).abs() < 1e-5, "{b:?}");
        assert!((b.min[1] + 0.3).abs() < 1e-5 && (b.max[1] + 0.1).abs() < 1e-5, "{b:?}");
        assert!((b.min[2] - 0.68).abs() < 1e-6 && (b.max[2] - 0.88).abs() < 1e-6, "{b:?}");
        assert!(out[0].is_manifold() && out[1].is_manifold());
        assert!(out[1].bounds().min[2] < 0.68, "the brackets reach below the box");
    }

    #[test]
    fn a_box_without_a_material_is_wood_and_a_set_material_wins() {
        let (m, o) = model();
        let place = &Place { outer: Side::Right, face: 0.1 };
        let out = meshes(&m, &o, &m.walls[0], (0.0, 2.7), place);
        assert_eq!(out[0].material, "window-box:finish:wood", "{:?}", out.iter().map(|x| x.material.as_str()).collect::<Vec<_>>());
        assert_eq!(out[1].material, "window-box-bracket:finish:wood");
        let set = Opening { window_box: Some(WindowBox { material: Some("oak".into()), ..Default::default() }), ..o.clone() };
        let out = meshes(&m, &set, &m.walls[0], (0.0, 2.7), place);
        assert_eq!(out[0].material, "window-box:item:oak");
    }
}
