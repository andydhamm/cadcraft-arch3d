//! The meshes of a pair of shutters: two leaves beside the frame, on the wall's outside face.
//!
//! Each leaf is a frame of its kind (slats, recessed panels or boards with battens) with hinges
//! and a holdback when hardware is fitted. The leaf's back stands 5 mm off the covering's outer
//! surface, so it never flickers against it.

use cadcraft_arch::shutters::{AIR, DEPTH, spans};
use cadcraft_doc::arch::{Opening, ShutterKind, Side, Wall};

use crate::boards::named;
use crate::mesh::Mesh;

/// Where the pair stands: which side of the wall is outside, and how far its outer surface lies
/// out of the wall's centre line (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub outer: Side,
    pub face: f64,
}

impl Place {
    pub(crate) fn new(outer: Side, face: f64) -> Self {
        Self { outer, face }
    }
}

/// The meshes of `o`'s shutters, one per leaf part. Empty when the opening has none or the
/// numbers do not make a leaf.
pub(crate) fn meshes(o: &Opening, wall: &Wall, (base, top): (f64, f64), place: &Place) -> Vec<Mesh> {
    let Some(s) = &o.shutters else { return Vec::new() };
    let Some(pair) = spans(o, place.outer) else { return Vec::new() };
    let dir = wall.end - wall.start;
    if dir.len() < 1e-9 || !dir.is_finite() {
        return Vec::new();
    }
    let frame = Frame { wall, dir: dir.normalized() };
    let sign = if place.outer == Side::Left { 1.0 } else { -1.0 };
    let z0 = base + o.sill;
    let z1 = (base + o.sill + o.height).min(top);
    if !(z1 - z0 > 0.05 && place.face.is_finite()) {
        return Vec::new();
    }
    let prefix = if o.kind == cadcraft_doc::arch::OpeningKind::Window { "window" } else { "door" };
    let centre_off = sign * (place.face + AIR + DEPTH / 2.0);
    let mut out = Vec::new();
    for (i, &(u0, u1)) in pair.iter().enumerate() {
        let side = if i == 0 { "left" } else { "right" };
        // A pair without a material of its own is painted the default dark green, so it
        // stands out from the wall; a material set on the pair wins.
        let material = s.material.as_deref().or(Some(cadcraft_arch::shutters::DEFAULT_MATERIAL));
        let mat = |part: &str| named(&format!("{prefix}-shutter-{part}-{side}"), material);
        let mut leaf = Mesh::new(&mat(s.kind.key()), o.id);
        let mut extra: Vec<Mesh> = Vec::new();
        match s.kind {
            ShutterKind::Louvred => {
                let (u_in, z_in) = inner(&frame, &mut leaf, (u0, u1), (z0, z1), centre_off, DEPTH);
                let mut slats = Mesh::new(&mat(&format!("{}-slats", s.kind.key())), o.id);
                let (sh, pitch) = (0.022, 0.085);
                let count = ((z_in.1 - z_in.0 - sh) / pitch).floor().max(1.0) as usize;
                for k in 0..count {
                    let z = z_in.0 + k as f64 * pitch;
                    frame.push_box(&mut slats, u_in, centre_off, (z, z + sh), DEPTH * 0.55);
                }
                if !slats.indices.is_empty() {
                    extra.push(slats);
                }
            }
            ShutterKind::Panelled => {
                let (u_in, z_in) = inner(&frame, &mut leaf, (u0, u1), (z0, z1), centre_off, DEPTH);
                let shrink = 0.02;
                frame.push_box(&mut leaf, (u_in.0 + shrink, u_in.1 - shrink), centre_off, (z_in.0 + shrink, z_in.1 - shrink), DEPTH * 0.5);
            }
            ShutterKind::BoardAndBatten => {
                let boards = ((u1 - u0) / 0.09).round().max(1.0) as usize;
                let step = (u1 - u0) / boards as f64;
                for b in 0..boards {
                    frame.push_box(&mut leaf, (u0 + b as f64 * step, u0 + (b + 1) as f64 * step), centre_off, (z0, z1), DEPTH);
                }
                if boards > 1 {
                    let mut battens = Mesh::new(&mat("battens"), o.id);
                    for b in 1..boards {
                        let joint = u0 + b as f64 * step;
                        // 16 mm proud of the boards' front, back flush with their back:
                        // face-on, a batten in the same colour only reads by its step.
                        frame.push_box(&mut battens, (joint - 0.025, joint + 0.025), centre_off + sign * 0.008, (z0, z1), DEPTH + 0.016);
                    }
                    if !battens.indices.is_empty() {
                        extra.push(battens);
                    }
                }
            }
        }
        if s.hardware {
            let mut hinges = Mesh::new(&named(&format!("{prefix}-shutter-hinge-{side}"), material), o.id);
            let edge = if i == 0 { u0 } else { u1 - 0.03 };
            for z in [z0 + 0.22, z1 - 0.28] {
                frame.push_box(&mut hinges, (edge, edge + 0.03), centre_off + sign * (DEPTH / 2.0 + 0.006), (z - 0.03, z + 0.03), 0.012);
            }
            if !hinges.indices.is_empty() {
                extra.push(hinges);
            }
            let mut holdback = Mesh::new(&named(&format!("{prefix}-shutter-holdback-{side}"), material), o.id);
            let mid = (z0 + z1) / 2.0;
            let free = if i == 0 { (u0, u0 + 0.045) } else { (u1 - 0.045, u1) };
            frame.push_box(&mut holdback, free, centre_off + sign * (DEPTH / 2.0 + 0.006), (mid - 0.035, mid + 0.035), 0.012);
            if !holdback.indices.is_empty() {
                extra.push(holdback);
            }
        }
        out.push(leaf);
        out.extend(extra);
    }
    out.retain(|m| !m.positions.is_empty());
    out
}

/// The frame round a leaf: stiles and rails, and the inner opening left between them.
fn inner(frame: &Frame, leaf: &mut Mesh, (u0, u1): (f64, f64), (z0, z1): (f64, f64), off: f64, depth: f64) -> ((f64, f64), (f64, f64)) {
    let stile = ((u1 - u0) / 4.0).min(0.07).max(0.02);
    let rail = ((z1 - z0) / 8.0).min(0.07).max(0.02);
    frame.push_box(leaf, (u0, u0 + stile), off, (z0, z1), depth);
    frame.push_box(leaf, (u1 - stile, u1), off, (z0, z1), depth);
    frame.push_box(leaf, (u0 + stile, u1 - stile), off, (z0, z0 + rail), depth);
    frame.push_box(leaf, (u0 + stile, u1 - stile), off, (z1 - rail, z1), depth);
    ((u0 + stile, u1 - stile), (z0 + rail, z1 - rail))
}

/// The wall's line, for placing boxes along it.
struct Frame<'a> {
    wall: &'a Wall,
    dir: cadcraft_geom::Vec2,
}

impl Frame<'_> {
    /// Add the box over `u` (along the wall from its start) and `z`, `depth` thick round `off`
    /// (signed, from the centre line to its left) to `mesh`.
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
    use cadcraft_doc::arch::{ArchModel, Opening, ShutterKind, Shutters, Wall};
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
            shutters: Some(Shutters::default()),
            ..Opening::default()
        };
        (m, o)
    }

    #[test]
    fn leaves_stand_outside_the_face_with_five_mm_of_air() {
        let (m, o) = model();
        let out = meshes(&o, &m.walls[0], (0.0, 2.7), &Place::new(Side::Right, 0.1));
        let leaves: Vec<&Mesh> = out
            .iter()
            .filter(|x| x.material.starts_with("window-shutter-louvred-left") || x.material.starts_with("window-shutter-louvred-right"))
            .collect();
        assert_eq!(leaves.len(), 2);
        assert_eq!(out.len(), 4, "each leaf carries its slats");
        for (leaf, (x0, x1)) in leaves.iter().zip([(3.77, 4.37), (5.63, 6.23)]) {
            let b = leaf.bounds();
            assert!((b.min[0] - x0).abs() < 1e-5 && (b.max[0] - x1).abs() < 1e-5, "{b:?}");
            assert!((b.min[1] + 0.145).abs() < 1e-5 && (b.max[1] + 0.105).abs() < 1e-5, "{b:?}");
            assert!((b.min[2] - 0.9).abs() < 1e-6 && (b.max[2] - 2.1).abs() < 1e-6, "{b:?}");
            assert!(leaf.is_manifold());
        }
    }

    #[test]
    fn a_pair_without_a_material_is_painted_the_dark_default_and_a_set_material_wins() {
        let (m, o) = model();
        let place = &Place::new(Side::Right, 0.1);
        let out = meshes(&o, &m.walls[0], (0.0, 2.7), place);
        assert!(
            out.iter().any(|x| x.material == "window-shutter-louvred-left:colour:#2e4f42"),
            "{:?}",
            out.iter().map(|x| x.material.as_str()).collect::<Vec<_>>()
        );
        let set = Opening { shutters: Some(Shutters { material: Some("oak".into()), ..Default::default() }), ..o.clone() };
        let out = meshes(&set, &m.walls[0], (0.0, 2.7), place);
        assert!(
            out.iter().any(|x| x.material == "window-shutter-louvred-left:item:oak"),
            "{:?}",
            out.iter().map(|x| x.material.as_str()).collect::<Vec<_>>()
        );
        assert!(!out.iter().any(|x| x.material.contains("colour:#2e4f42")));
    }

    #[test]
    fn each_kind_names_its_meshes_and_louvres_have_slats() {
        let (m, o) = model();
        for kind in ShutterKind::ALL {
            let out = meshes(
                &Opening { shutters: Some(Shutters { kind, hardware: true, ..Default::default() }), ..o.clone() },
                &m.walls[0],
                (0.0, 2.7),
                &Place::new(Side::Right, 0.1),
            );
            let names: Vec<&str> = out.iter().map(|x| x.material.as_str()).collect();
            assert!(names.iter().any(|n| n.starts_with(&format!("window-shutter-{}-left", kind.key()))), "{kind:?}: {names:?}");
            assert!(names.iter().any(|n| n.starts_with("window-shutter-hinge-left")), "{kind:?}: {names:?}");
            assert!(names.iter().any(|n| n.starts_with("window-shutter-holdback-left")), "{kind:?}: {names:?}");
            if kind == ShutterKind::Louvred {
                assert!(names.iter().any(|n| n.starts_with("window-shutter-louvred-slats-left")), "{names:?}");
            }
        }
    }
}
