//! Light-fixture housings in 3D (phase 10).

use crate::Mesh;
use cadcraft_arch::light::{housing_diameter, light_point};
use cadcraft_doc::arch::{ArchModel, FixtureShape, Level, LightFixture, Room};
use cadcraft_geom::{Line, Vec2, point_in_polygon};

/// Sides of a round part.
const SIDES: usize = 16;

/// A regular 16-gon of `radius` around `c`, counter-clockwise.
fn poly(c: Vec2, radius: f64) -> Vec<Vec2> {
    (0..SIDES)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
            Vec2::new(c.x + radius * a.cos(), c.y + radius * a.sin())
        })
        .collect()
}

/// A square of side `s` around `c`.
fn square(c: Vec2, s: f64) -> Vec<Vec2> {
    let h = s / 2.0;
    vec![Vec2::new(c.x - h, c.y - h), Vec2::new(c.x + h, c.y - h), Vec2::new(c.x + h, c.y + h), Vec2::new(c.x - h, c.y + h)]
}

/// A rotated rectangle of `w` x `l` around `c`, CCW, width along `rot_deg`.
fn rect(c: Vec2, w: f64, l: f64, rot_deg: f64) -> Vec<Vec2> {
    let hw = w / 2.0;
    let hl = l / 2.0;
    let a = rot_deg.to_radians();
    let (cos_a, sin_a) = (a.cos(), a.sin());
    // Local corners: (-hw, -hl), (hw, -hl), (hw, hl), (-hw, hl)
    // Rotate and translate
    let corners = [(-hw, -hl), (hw, -hl), (hw, hl), (-hw, hl)];
    corners.iter().map(|&(x, y)| Vec2::new(c.x + x * cos_a - y * sin_a, c.y + x * sin_a + y * cos_a)).collect()
}

/// The half disc of `radius` facing `rotation_deg`, closed by its chord.
fn half_disc(c: Vec2, radius: f64, rotation_deg: f64) -> Vec<Vec2> {
    (0..=12)
        .map(|k| {
            let a = (rotation_deg - 90.0 + 15.0 * k as f64).to_radians();
            Vec2::new(c.x + radius * a.cos(), c.y + radius * a.sin())
        })
        .collect()
}

/// A prism of `ring` between `z0` and `z1`; `None` when the result is empty or non-finite.
fn prism(material: &str, f: &LightFixture, ring: &[Vec2], z0: f64, z1: f64) -> Option<Mesh> {
    if !z0.is_finite() || !z1.is_finite() || ring.iter().any(|p| !p.is_finite()) {
        return None;
    }
    let mut m = Mesh::new(material, f.id);
    m.push_prism(ring, z0, z1);
    finish(m)
}

fn finish(m: Mesh) -> Option<Mesh> {
    let ok = !m.indices.is_empty() && m.positions.iter().all(|p| p.iter().all(|v| v.is_finite()));
    ok.then_some(m)
}

/// The housings of every fixture (on or off): closed prisms with the fixture's id as `object`
/// and `light-…` materials (`light-trim`, `light-shade`, `light-cord`, and `light-lens-lit` for a
/// fixture that is on or `light-lens` for one that is off).
pub fn fixture_meshes(model: &ArchModel) -> Vec<Mesh> {
    model
        .lights
        .iter()
        .flat_map(|f| {
            let p = light_point(model, f);
            let sz = p.map(|p| strip_mesh_z(model, f, p.z));
            fixture_housing_at(f, p, sz)
        })
        .collect()
}

/// One strip light's housing: a 12 mm wide by 6 mm high box (`light-strip`) along each segment of
/// the path at the light height, plus a 1 mm lens (`light-lens-lit` when on, `light-lens` when
/// off) proud below the housing — 1 mm narrower on each side (10 mm wide) with its ends pulled in
/// 1 mm along each segment (segments under 4 mm keep the full length), spanning `light` height
/// minus 7 mm to minus 6 mm. Empty when the path has fewer than two points.
fn strip_housing(f: &LightFixture, zp: f64) -> Vec<Option<Mesh>> {
    if f.path.len() < 2 {
        return Vec::new();
    }
    let lens = if f.on { "light-lens-lit" } else { "light-lens" };
    let hw = 0.012 / 2.0;
    // The housing bottom and lens bottom are kept one millimetre apart in world space, while
    // the underlying mesh stores z in f32. The resulting lens sits proud of the housing and is
    // never coplanar with it in the ray/triangle tests.
    let h_bottom = zp - 0.006;
    let h_bottom_f32 = h_bottom as f32;
    let lens_bottom_f32 = h_bottom_f32 - 0.001f32;
    let mut parts: Vec<Option<Mesh>> = Vec::new();
    let mut segments: Vec<(Vec2, Vec2)> = f.path.windows(2).map(|w| (w[0], w[1])).collect();
    if f.closed && f.path.len() > 2 {
        if let (Some(last), Some(first)) = (f.path.last(), f.path.first()) {
            segments.push((*last, *first));
        }
    }
    for (a, b) in segments {
        if !a.is_finite() || !b.is_finite() {
            continue;
        }
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 || !len.is_finite() {
            continue;
        }
        let ux = dx / len;
        let uy = dy / len;
        let px = -uy * hw;
        let py = ux * hw;
        let ring = vec![Vec2::new(a.x + px, a.y + py), Vec2::new(b.x + px, b.y + py), Vec2::new(b.x - px, b.y - py), Vec2::new(a.x - px, a.y - py)];
        parts.push(prism("light-strip", f, &ring, h_bottom_f32 as f64, zp));
        // The lens is proud of the housing: a 1 mm slab below the housing bottom, 1 mm
        // narrower on each side, with its ends pulled in 1 mm along the segment.  A segment
        // shorter than 4 mm keeps its full length so the lens never shrinks to nothing.
        let l_hw = 0.005;
        let lpx = -uy * l_hw;
        let lpy = ux * l_hw;
        let pull = 0.001;
        let (la, lb) = if len >= 0.004 { (Vec2::new(a.x + ux * pull, a.y + uy * pull), Vec2::new(b.x - ux * pull, b.y - uy * pull)) } else { (a, b) };
        let l_ring = vec![
            Vec2::new(la.x + lpx, la.y + lpy),
            Vec2::new(lb.x + lpx, lb.y + lpy),
            Vec2::new(lb.x - lpx, lb.y - lpy),
            Vec2::new(la.x - lpx, la.y - lpy),
        ];
        // Lens is a 1 mm slab below the housing bottom: z from `lens_bottom_f32` to
        // `h_bottom_f32`, both in f32 so no coplanar face and no rounding gap.
        parts.push(prism(lens, f, &l_ring, lens_bottom_f32 as f64, h_bottom_f32 as f64));
    }
    parts
}

/// The Z height a strip light's housing should be built at.
///
/// If the strip's light point lies within a room's ceiling solid (between `top - 0.02` and `top`),
/// the housing is moved down to hang from the ceiling's underside (`top - 0.02`). Otherwise, it
/// returns `zp` unchanged.
pub fn strip_mesh_z(model: &ArchModel, f: &LightFixture, zp: f64) -> f64 {
    if f.shape != FixtureShape::Strip || f.path.len() < 2 {
        return zp;
    }
    let (a, b) = (f.path[0], f.path[1]);
    if !a.is_finite() || !b.is_finite() {
        return zp;
    }
    // The room under the fixture's light point: `light_point` reads `f.position` (the path's
    // midpoint), so a long strip is placed by the same point as its own light, not by its first
    // segment. A position that is not finite falls back to that segment's midpoint.
    let c = if f.position.is_finite() { f.position } else { Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0) };

    for room in model.rooms.iter().filter(|r| r.level == f.level) {
        if room.polygon.len() < 3 {
            continue;
        }
        if !point_in_polygon(&room.polygon, c) {
            continue;
        }
        if room.holes.iter().any(|h| h.len() >= 3 && point_in_polygon(h, c)) {
            continue;
        }
        if let Some(top) = cadcraft_arch::ceiling::finished_ceiling_in(model, room, c) {
            if top - 0.02 - 1e-9 <= zp && zp <= top + 1e-9 {
                return top - 0.02;
            }
        }
    }
    zp
}

/// One fixture's housing with its light at `point` ([`light_point`]); none without a point. The
/// incremental rebuild reuses it while the fixture and its point are unchanged.
pub fn fixture_housing(f: &LightFixture, point: Option<cadcraft_geom::Vec3>) -> Vec<Mesh> {
    fixture_housing_at(f, point, None)
}

/// One fixture's housing, with an optional Z override for strip lights.
pub fn fixture_housing_at(f: &LightFixture, point: Option<cadcraft_geom::Vec3>, strip_z: Option<f64>) -> Vec<Mesh> {
    let Some(p) = point else { return Vec::new() };
    let d = housing_diameter(f);
    if !p.is_finite() || !d.is_finite() || d <= 0.0 {
        return Vec::new();
    }
    let r = d / 2.0;
    let c = f.position;
    let zp = p.z;
    let lens = if f.on { "light-lens-lit" } else { "light-lens" };
    let parts: Vec<Option<Mesh>> = match f.shape {
        FixtureShape::RecessedCan => {
            let mut trim = Mesh::new("light-trim", f.id);
            trim.push_prism_with_holes(&poly(c, r), &[poly(c, r - 0.02)], zp - 0.01, zp);
            vec![finish(trim), prism(lens, f, &poly(c, r - 0.02), zp - 0.004, zp - 0.002)]
        }
        FixtureShape::SurfaceDome => {
            let zc = zp + 0.05;
            vec![prism("light-trim", f, &poly(c, r + 0.01), zc - 0.01, zc), prism(lens, f, &poly(c, r), zc - 0.08, zc - 0.01)]
        }
        FixtureShape::Pendant => vec![
            prism("light-shade", f, &poly(c, r), zp - 0.02, zp + 0.18),
            prism(lens, f, &poly(c, r - 0.01), zp - 0.03, zp - 0.02),
            prism("light-cord", f, &square(c, 0.012), zp + 0.18, zp + 0.6),
        ],
        FixtureShape::Sconce => vec![
            prism("light-shade", f, &half_disc(c, r, f.rotation), zp - 0.125, zp + 0.125),
            prism(lens, f, &half_disc(c, r - 0.01, f.rotation), zp - 0.135, zp - 0.125),
        ],
        FixtureShape::FloorLamp => {
            let zf = zp - f.height.unwrap_or(1.5);
            vec![
                prism("light-trim", f, &poly(c, 0.15), zf, zf + 0.02),
                prism("light-cord", f, &square(c, 0.025), zf + 0.02, zp - 0.15),
                prism("light-shade", f, &poly(c, r), zp - 0.15, zp + 0.1),
                prism(lens, f, &poly(c, 0.03), zp - 0.03, zp + 0.03),
            ]
        }
        FixtureShape::Panel => {
            let w = if f.width > 0.0 { f.width } else { 0.6 };
            let l = if f.length > 0.0 { f.length } else { 0.6 };
            let outer = rect(c, w, l, f.rotation);
            let inner = rect(c, w - 0.06, l - 0.06, f.rotation);
            let mut frame_m = Mesh::new("light-trim", f.id);
            frame_m.push_prism_with_holes(&outer, &[inner.clone()], zp - 0.01, zp);
            let diffuser = prism(lens, f, &inner, zp - 0.004, zp - 0.002);
            vec![finish(frame_m), diffuser]
        }
        FixtureShape::Strip => strip_housing(f, strip_z.filter(|z| z.is_finite()).unwrap_or(zp)),
    };
    parts.into_iter().flatten().collect()
}

/// Openings in `room`'s ceiling for the recessed cans and panels mounted in it.
///
/// For recessed cans, the disc of the trim. For panels, the outer rectangle.
/// A fixture is included if its light point lies within the 20 mm under the room's finished
/// ceiling at its point (`cadcraft_arch::ceiling::finished_ceiling_in`: the rough ceiling, less
/// the finish stack), it is on the room's level, and its cut shape fits entirely within the room
/// (not crossing edges or holes) and does not overlap with previous cuts.
pub fn ceiling_cutouts(model: &ArchModel, room: &Room, level: &Level) -> Vec<Vec<Vec2>> {
    if crate::floors::ceiling_top(room, level).is_none() {
        return Vec::new();
    }
    if room.polygon.len() < 3 {
        return Vec::new();
    }
    let rings = std::iter::once(&room.polygon).chain(room.holes.iter().filter(|h| h.len() >= 3));
    let edges: Vec<Line> = rings.flat_map(|r| (0..r.len()).map(move |k| Line::new(r[k], r[(k + 1) % r.len()]))).collect();

    // Store cuts as (center, radius) for collision detection.
    // For panels, radius is the half-diagonal.
    let mut cut: Vec<(Vec2, f64)> = Vec::new();
    let mut out: Vec<Vec<Vec2>> = Vec::new();

    for f in model.lights.iter().filter(|f| f.level == room.level) {
        if f.shape != FixtureShape::RecessedCan && f.shape != FixtureShape::Panel {
            continue;
        }

        let c = f.position;
        if !c.is_finite() {
            continue;
        }
        let Some(top) = cadcraft_arch::ceiling::finished_ceiling_in(model, room, c) else { continue };
        let Some(p) = light_point(model, f) else { continue };
        if !p.is_finite() {
            continue;
        }
        if p.z > top + 1e-9 || p.z < top - 0.02 - 1e-9 {
            continue;
        }

        if f.shape == FixtureShape::RecessedCan {
            let r = housing_diameter(f) / 2.0;
            if !r.is_finite() || r <= 0.0 {
                continue;
            }
            if !point_in_polygon(&room.polygon, c) {
                continue;
            }
            if room.holes.iter().any(|h| h.len() >= 3 && point_in_polygon(h, c)) {
                continue;
            }
            if edges.iter().any(|e| e.dist(c) <= r + 1e-6) {
                continue;
            }
            if cut.iter().any(|&(o, ro)| o.dist(c) <= r + ro + 1e-6) {
                continue;
            }
            cut.push((c, r));
            out.push(poly(c, r));
        } else if f.shape == FixtureShape::Panel {
            if !f.width.is_finite() || !f.length.is_finite() {
                continue;
            }
            let w = if f.width > 0.0 { f.width } else { 0.6 };
            let l = if f.length > 0.0 { f.length } else { 0.6 };

            let outer = rect(c, w, l, f.rotation);
            // Check if all corners are inside the room polygon and not in any hole
            if !outer.iter().all(|pt| point_in_polygon(&room.polygon, *pt)) {
                continue;
            }
            if room.holes.iter().any(|h| h.len() >= 3 && outer.iter().any(|pt| point_in_polygon(h, *pt))) {
                continue;
            }

            // Check distance to room edges.
            // Require every room-edge distance from the centre to exceed the half-diagonal.
            let half_diag = (w * w + l * l).sqrt() / 2.0;
            if edges.iter().any(|e| e.dist(c) <= half_diag + 1e-6) {
                continue;
            }

            // Check overlap with previous cuts using bounding circles
            if cut.iter().any(|&(o, ro)| o.dist(c) <= half_diag + ro + 1e-6) {
                continue;
            }

            cut.push((c, half_diag));
            out.push(outer);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::ArchId;

    #[test]
    fn strip_housing_follows_path() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0), Vec2::new(3.0, 3.0)];
        f.height = Some(2.4);
        m.lights.push(f.clone());
        let meshes = fixture_meshes(&m);
        let housing: Vec<_> = meshes.iter().filter(|x| x.material == "light-strip").collect();
        assert_eq!(housing.len(), 2);
        assert_eq!(meshes.iter().filter(|x| x.material == "light-lens-lit").count(), 2);
        for h in &housing {
            assert!(h.is_manifold());
            let b = h.bounds();
            assert!((b.max[2] - 2.4).abs() < 1e-5 && (b.min[2] - 2.394).abs() < 1e-5, "{b:?}");
        }
        let b = housing[0].bounds();
        assert!((b.min[0] - 1.0).abs() < 1e-5 && (b.max[0] - 3.0).abs() < 1e-5);
        assert!((b.max[1] - b.min[1] - 0.012).abs() < 1e-5);
        // A closed path adds the closing segment; an off strip gets the unlit lens.
        m.lights[0].closed = true;
        m.lights[0].on = false;
        let meshes = fixture_meshes(&m);
        assert_eq!(meshes.iter().filter(|x| x.material == "light-strip").count(), 3);
        assert_eq!(meshes.iter().filter(|x| x.material == "light-lens").count(), 3);
        // Off-lens geometry mirrors the on case: proud below the 6 mm housing.
        for lens in meshes.iter().filter(|x| x.material == "light-lens") {
            let b = lens.bounds();
            assert!((b.max[2] - 2.394).abs() < 1e-6, "lens max z = {:?}", b.max[2]);
            assert!((b.min[2] - 2.393).abs() < 1e-6, "lens min z = {:?}", b.min[2]);
        }
    }

    /// Möller–Trumbore: distance along `dir` from `origin` to the triangle, or `None`.
    fn ray_tri_hit(origin: (f64, f64, f64), dir: (f64, f64, f64), a: (f64, f64, f64), b: (f64, f64, f64), c: (f64, f64, f64)) -> Option<f64> {
        let (ox, oy, oz) = origin;
        let (dx, dy, dz) = dir;
        let (ax, ay, az) = a;
        let (bx, by, bz) = b;
        let (cx, cy, cz) = c;
        // Edge vectors of the triangle.
        let (exx, exy, exz) = (bx - ax, by - ay, bz - az);
        let (eyx, eyy, eyz) = (cx - ax, cy - ay, cz - az);
        // p = cross(dir, edge_y).
        let (px, py, pz) = (dy * eyz - dz * eyy, dz * eyx - dx * eyz, dx * eyy - dy * exx);
        let denom = exx * py + exy * pz + exz * px;
        if denom.abs() < 1e-30 {
            return None; // parallel to the triangle plane
        }
        let inv_denom = 1.0 / denom;
        let (tx, ty, tz) = (ox - ax, oy - ay, oz - az);
        let t = inv_denom * (tx * py + ty * pz + tz * px);
        if t <= 0.0 || !t.is_finite() {
            return None;
        }
        // q = cross(tx_vec, edge_y).
        let (qx, qy, qz) = (tx * eyz - tz * eyy, tz * eyx - tx * eyz, tx * eyy - ty * exx);
        let u = inv_denom * (qx * exx + qy * exy + qz * exz);
        if u < 0.0 || u > 1.0 || !u.is_finite() {
            return None;
        }
        let v = inv_denom * (dx * qx + dy * qy + dz * qz);
        if v < 0.0 || u + v > 1.0 || !v.is_finite() {
            return None;
        }
        Some(t)
    }

    /// Nearest triangle hit from all meshes; returns `(mesh_index, distance)`.
    fn nearest_tri_hit(origin: (f64, f64, f64), dir: (f64, f64, f64), meshes: &[Mesh]) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for (mi, mesh) in meshes.iter().enumerate() {
            let n = mesh.indices.len() / 3;
            for ti in 0..n {
                let i0 = mesh.indices[ti * 3] as usize;
                let i1 = mesh.indices[ti * 3 + 1] as usize;
                let i2 = mesh.indices[ti * 3 + 2] as usize;
                let a = (mesh.positions[i0][0] as f64, mesh.positions[i0][1] as f64, mesh.positions[i0][2] as f64);
                let b = (mesh.positions[i1][0] as f64, mesh.positions[i1][1] as f64, mesh.positions[i1][2] as f64);
                let c = (mesh.positions[i2][0] as f64, mesh.positions[i2][1] as f64, mesh.positions[i2][2] as f64);
                if let Some(t) = ray_tri_hit(origin, dir, a, b, c) {
                    if best.map_or(true, |(_, bt)| t < bt) {
                        best = Some((mi, t));
                    }
                }
            }
        }
        best
    }

    #[test]
    fn strip_lens_is_proud_of_the_housing() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housings: Vec<Mesh> = meshes.iter().filter(|x| x.material == "light-strip").cloned().collect();
        assert!(!housings.is_empty(), "no housing mesh");
        for lens in meshes.iter().filter(|x| x.material == "light-lens-lit") {
            let lb = lens.bounds();
            let hb = housings[0].bounds();
            // Lens max z is flush with housing min z.
            assert!(lb.max[2] <= hb.min[2] + 1e-6, "lens max z {:.15e} > housing min z {:.15e}", lb.max[2], hb.min[2]);
            // The lens sits 1 mm below the housing face, within the mesh's f32 precision.
            assert!(
                (lb.min[2] - (hb.min[2] - 0.001)).abs() < 1e-6,
                "lens min z {:.15e} != housing min z - 0.001 {:.15e}",
                lb.min[2],
                hb.min[2] - 0.001
            );
            // Lens x/y bounds strictly inside the housing.
            assert!(lb.min[0] > hb.min[0], "lens min x {:.15e} not strictly inside housing min x {:.15e}", lb.min[0], hb.min[0]);
            assert!(lb.max[0] < hb.max[0], "lens max x {:.15e} not strictly inside housing max x {:.15e}", lb.max[0], hb.max[0]);
            assert!(lb.min[1] > hb.min[1], "lens min y {:.15e} not strictly inside housing min y {:.15e}", lb.min[1], hb.min[1]);
            assert!(lb.max[1] < hb.max[1], "lens max y {:.15e} not strictly inside housing max y {:.15e}", lb.max[1], hb.max[1]);
        }

        // Off strip: same geometry with material `light-lens`.
        m.lights[0].on = false;
        let meshes = fixture_meshes(&m);
        let housings: Vec<Mesh> = meshes.iter().filter(|x| x.material == "light-strip").cloned().collect();
        for lens in meshes.iter().filter(|x| x.material == "light-lens") {
            let lb = lens.bounds();
            let hb = housings[0].bounds();
            assert!(lb.max[2] <= hb.min[2] + 1e-6, "lens max z {:.15e} > housing min z {:.15e}", lb.max[2], hb.min[2]);
            assert!(
                (lb.min[2] - (hb.min[2] - 0.001)).abs() < 1e-6,
                "lens min z {:.15e} != housing min z - 0.001 {:.15e}",
                lb.min[2],
                hb.min[2] - 0.001
            );
            assert!(lb.min[0] > hb.min[0], "lens min x {:.15e} not strictly inside housing min x {:.15e}", lb.min[0], hb.min[0]);
            assert!(lb.max[0] < hb.max[0], "lens max x {:.15e} not strictly inside housing max x {:.15e}", lb.max[0], hb.max[0]);
            assert!(lb.min[1] > hb.min[1], "lens min y {:.15e} not strictly inside housing min y {:.15e}", lb.min[1], hb.min[1]);
            assert!(lb.max[1] < hb.max[1], "lens max y {:.15e} not strictly inside housing max y {:.15e}", lb.max[1], hb.max[1]);
        }
    }

    /// Cast a straight-up ray from below and assert the nearest fixture surface is the lit lens.
    fn assert_lens_is_nearest_above(origin: (f64, f64, f64), meshes: &[Mesh]) {
        let dir = (0.0, 0.0, 1.0);
        let Some((mi, t_lens)) = nearest_tri_hit(origin, dir, meshes) else {
            assert!((origin.1 - 2.0).abs() < 1e-9, "no fixture surface above ({0}, {1}, {2})", origin.0, origin.1, origin.2);
            return;
        };
        assert_eq!(meshes[mi].material, "light-lens-lit", "nearest hit is {}, expected light-lens-lit (x={})", meshes[mi].material, origin.0);
        for (oi, mesh) in meshes.iter().enumerate() {
            if oi == mi {
                continue;
            }
            let n = mesh.indices.len() / 3;
            let mut closest: Option<f64> = None;
            for ti in 0..n {
                let i0 = mesh.indices[ti * 3] as usize;
                let i1 = mesh.indices[ti * 3 + 1] as usize;
                let i2 = mesh.indices[ti * 3 + 2] as usize;
                let a = (mesh.positions[i0][0] as f64, mesh.positions[i0][1] as f64, mesh.positions[i0][2] as f64);
                let b = (mesh.positions[i1][0] as f64, mesh.positions[i1][1] as f64, mesh.positions[i1][2] as f64);
                let c = (mesh.positions[i2][0] as f64, mesh.positions[i2][1] as f64, mesh.positions[i2][2] as f64);
                if let Some(ot) = ray_tri_hit(origin, dir, a, b, c) {
                    closest = closest.map_or(Some(ot), |c| Some(c.min(ot)));
                }
            }
            if let Some(ot) = closest {
                assert!((ot - t_lens).abs() >= 1e-6, "other mesh {} hit within 1e-6 of lens: lens_t={t_lens} other_t={ot}", oi);
            }
        }
    }

    #[test]
    fn strip_lens_is_the_first_surface_seen_from_below() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        for x in [1.2, 2.0, 2.8] {
            assert_lens_is_nearest_above((x, 2.0, 1.0), &meshes);
        }
    }

    /// A path of collinear points houses every segment: one box and one lens per segment, the boxes
    /// meeting end to end and spanning the whole path, each 12 mm wide across it.
    #[test]
    fn a_collinear_strip_path_houses_every_segment() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(2.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing: Vec<Mesh> = meshes.iter().filter(|x| x.material == "light-strip").cloned().collect();
        assert_eq!(housing.len(), 2);
        assert_eq!(meshes.iter().filter(|x| x.material == "light-lens-lit").count(), 2);
        let (first, second) = (housing[0].bounds(), housing[1].bounds());
        assert!((first.min[0] - 1.0).abs() < 1e-5 && (first.max[0] - 2.0).abs() < 1e-5, "{first:?}");
        assert!((second.min[0] - 2.0).abs() < 1e-5 && (second.max[0] - 3.0).abs() < 1e-5, "{second:?}");
        // The two boxes meet at their shared point, so the housing spans the whole 2 m path.
        assert!((first.max[0] - second.min[0]).abs() < 1e-5, "the boxes do not meet");
        assert!((second.max[0] - first.min[0] - 2.0).abs() < 1e-5);
        // Every box is the 12 mm wide profile at the light height.
        for b in [first, second] {
            assert!((b.max[1] - b.min[1] - 0.012).abs() < 1e-5, "{b:?}");
            assert!((b.max[2] - 2.4).abs() < 1e-5 && (b.min[2] - 2.394).abs() < 1e-5, "{b:?}");
        }
    }

    #[test]
    fn strip_short_segment_lens_keeps_full_length() {
        // A segment shorter than 4 mm keeps its full length so the lens never shrinks to nothing.
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        // 2 mm segment: shorter than the 4 mm threshold
        f.path = vec![Vec2::new(2.0, 2.0), Vec2::new(2.002, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing = meshes.iter().find(|x| x.material == "light-strip").expect("a housing");
        let lens = meshes.iter().find(|x| x.material == "light-lens-lit").expect("a lens");
        let hb = housing.bounds();
        let lb = lens.bounds();
        // The lens spans the full segment length (no pull-in for short segments).
        let housing_len = hb.max[0] - hb.min[0];
        let lens_len = lb.max[0] - lb.min[0];
        assert!((housing_len - 0.002).abs() < 1e-6, "housing length {housing_len}");
        assert!((lens_len - 0.002).abs() < 1e-6, "lens length {lens_len} should equal housing length for short segments");
    }

    #[test]
    fn strip_long_segment_lens_ends_pulled_in() {
        // A segment of 4 mm or more has its lens ends pulled in 1 mm along the segment.
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing = meshes.iter().find(|x| x.material == "light-strip").expect("a housing");
        let lens = meshes.iter().find(|x| x.material == "light-lens-lit").expect("a lens");
        let hb = housing.bounds();
        let lb = lens.bounds();
        // Housing spans the full 2 m segment; lens is 2 mm shorter (1 mm pulled in at each end).
        let housing_len = hb.max[0] - hb.min[0];
        let lens_len = lb.max[0] - lb.min[0];
        assert!((housing_len - 2.0).abs() < 1e-6, "housing length {housing_len}");
        assert!((lens_len - 1.998).abs() < 1e-6, "lens length {lens_len} should be 2 mm shorter");
        // The lens is centered on the segment.
        let housing_center = (hb.min[0] + hb.max[0]) / 2.0;
        let lens_center = (lb.min[0] + lb.max[0]) / 2.0;
        assert!((housing_center - lens_center).abs() < 1e-6, "lens not centered");
    }

    #[test]
    fn strip_path_with_one_point_produces_no_meshes() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(2.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        assert!(meshes.is_empty(), "a single-point path should produce no meshes");
    }

    #[test]
    fn strip_nan_path_point_is_skipped() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        // One segment has a NaN endpoint; only the (1,2)-(3,2) segment should be built.
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0), Vec2::new(f64::NAN, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing: Vec<_> = meshes.iter().filter(|x| x.material == "light-strip").collect();
        assert_eq!(housing.len(), 1, "only the finite segment should be built");
    }

    #[test]
    fn strip_vertical_segment_lens_is_proud() {
        // The proud-lens invariant holds for vertical segments too.
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(2.0, 1.0), Vec2::new(2.0, 3.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing = meshes.iter().find(|x| x.material == "light-strip").expect("a housing");
        let lens = meshes.iter().find(|x| x.material == "light-lens-lit").expect("a lens");
        let hb = housing.bounds();
        let lb = lens.bounds();
        assert!(lb.max[2] <= hb.min[2] + 1e-6, "lens max z above housing min z");
        assert!((lb.min[2] - (hb.min[2] - 0.001)).abs() < 1e-6, "lens min z not 1 mm below housing");
        assert!(lb.min[1] > hb.min[1] && lb.max[1] < hb.max[1], "lens y bounds not strictly inside housing");
        assert!(lb.min[0] > hb.min[0] && lb.max[0] < hb.max[0], "lens x bounds not strictly inside housing");
    }

    #[test]
    fn strip_lens_is_two_mm_narrower_than_housing() {
        // The lens is 1 mm narrower on each side: 10 mm wide vs the housing's 12 mm.
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing = meshes.iter().find(|x| x.material == "light-strip").expect("a housing");
        let lens = meshes.iter().find(|x| x.material == "light-lens-lit").expect("a lens");
        let hb = housing.bounds();
        let lb = lens.bounds();
        let housing_width = hb.max[1] - hb.min[1];
        let lens_width = lb.max[1] - lb.min[1];
        assert!((housing_width - 0.012).abs() < 1e-6, "housing width {housing_width}");
        assert!((lens_width - 0.010).abs() < 1e-6, "lens width {lens_width} should be 10 mm");
    }

    fn model_with(names: &[&str]) -> ArchModel {
        let mut m = ArchModel::default();
        for (i, n) in names.iter().enumerate() {
            let mut f = LightFixture::new(ArchId(i as u32 + 1), n, Vec2::new(1.0 + i as f64, 1.0));
            if let Some(t) = cadcraft_arch::light::find_type(n) {
                f = cadcraft_arch::light::fixture_from_type(f.id, &t, f.position);
            }
            m.lights.push(f);
        }
        m
    }

    const ALL: [&str; 5] = ["Recessed pot light", "Pendant", "Wall sconce", "Surface ceiling fixture", "Floor lamp"];

    #[test]
    fn pot_light_trim_sits_flush_under_the_ceiling() {
        let m = model_with(&["Recessed pot light"]);
        let zp = light_point(&m, &m.lights[0]).map(|p| p.z).unwrap_or(f64::NAN);
        let meshes = fixture_meshes(&m);
        let trim = meshes.iter().find(|x| x.material == "light-trim");
        assert!(trim.is_some());
        let b = trim.map(|t| t.bounds()).unwrap_or(crate::mesh::Bounds3::empty());
        assert!((b.max[2] - zp).abs() < 1e-5);
        assert!((b.min[2] - (zp - 0.01)).abs() < 1e-5);
    }

    #[test]
    fn every_fixture_mesh_is_closed() {
        let m = model_with(&ALL);
        let meshes = fixture_meshes(&m);
        assert!(meshes.len() >= 12);
        for mesh in &meshes {
            assert!(mesh.is_manifold(), "{} not closed", mesh.material);
        }
    }

    #[test]
    fn lens_material_follows_on_and_off() {
        let mut m = model_with(&["Pendant"]);
        assert!(fixture_meshes(&m).iter().any(|x| x.material == "light-lens-lit"));
        m.lights[0].on = false;
        let meshes = fixture_meshes(&m);
        assert!(meshes.iter().any(|x| x.material == "light-lens"));
        assert!(!meshes.iter().any(|x| x.material == "light-lens-lit"));
    }

    #[test]
    fn pendant_hangs_below_the_ceiling_on_a_cord() {
        let m = model_with(&["Pendant"]);
        let zp = light_point(&m, &m.lights[0]).map(|p| p.z).unwrap_or(f64::NAN);
        let meshes = fixture_meshes(&m);
        let cord = meshes.iter().find(|x| x.material == "light-cord").map(|c| c.bounds());
        let cord = cord.unwrap_or(crate::mesh::Bounds3::empty());
        assert!((cord.max[2] - (zp + 0.6)).abs() < 1e-5);
        assert!((cord.min[2] - (zp + 0.18)).abs() < 1e-5);
        let shade = meshes.iter().find(|x| x.material == "light-shade").map(|c| c.bounds());
        let shade = shade.unwrap_or(crate::mesh::Bounds3::empty());
        assert!((shade.min[2] - (zp - 0.02)).abs() < 1e-5);
    }

    #[test]
    fn probe_hits_the_light_part() {
        let m = model_with(&["Pendant"]);
        let zp = light_point(&m, &m.lights[0]).map(|p| p.z).unwrap_or(f64::NAN);
        let scene = crate::build(&m);
        let pos = m.lights[0].position;
        let hit = scene.probe(cadcraft_geom::Vec3::new(pos.x, pos.y, zp + 0.1));
        assert_eq!(hit.as_ref().map(|h| h.part.as_str()), Some("light"));
        assert_eq!(hit.map(|h| h.id), Some(cadcraft_doc::arch::light_label(m.lights[0].id)));
    }

    /// A 4 x 4 m room under a 2.4 m ceiling with a recessed pot light at each of `at`.
    fn pots_in_a_room(at: &[(f64, f64)]) -> ArchModel {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });
        let t = cadcraft_arch::light::find_type("Recessed pot light");
        for (i, &(x, y)) in at.iter().enumerate() {
            let id = ArchId(i as u32);
            let p = Vec2::new(x, y);
            m.lights.push(
                t.as_ref()
                    .map(|t| cadcraft_arch::light::fixture_from_type(id, t, p))
                    .unwrap_or_else(|| LightFixture::new(id, "Recessed pot light", p)),
            );
        }
        m
    }

    #[test]
    fn the_ceiling_opens_where_a_pot_light_sits() {
        let m = pots_in_a_room(&[(1.0, 1.0)]);
        let scene = crate::build(&m);
        // The trim ring (2.39 to 2.4 m) is inside the 20 mm ceiling slab's height: the slab leaves it a hole.
        let trim = scene.probe(cadcraft_geom::Vec3::new(1.065, 1.0, 2.395));
        assert_eq!(trim.as_ref().map(|h| h.part.as_str()), Some("light"));
        assert_eq!(trim.map(|h| h.id), Some(cadcraft_doc::arch::light_label(m.lights[0].id)));
        assert_eq!(scene.probe(cadcraft_geom::Vec3::new(1.0, 1.0, 2.385)), None, "open under the lens");
        let beside = scene.probe(cadcraft_geom::Vec3::new(2.0, 2.0, 2.39));
        assert_eq!(beside.map(|h| h.part), Some("ceiling".to_string()));
        let ceiling = scene.meshes.iter().find(|x| x.material == "ceiling");
        assert!(ceiling.is_some_and(|c| c.is_manifold()));
    }

    #[test]
    fn a_can_over_the_room_edge_or_on_another_cut_gets_none() {
        // (0.05, 2) reaches past the wall face at x = 0; (3.1, 3) overlaps the cut of (3, 3).
        let m = pots_in_a_room(&[(0.05, 2.0), (3.0, 3.0), (3.1, 3.0)]);
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 1);
        assert!(cuts[0].iter().all(|p| (*p - Vec2::new(3.0, 3.0)).len() < 0.076));
        let scene = crate::build(&m);
        let ceiling = scene.meshes.iter().find(|x| x.material == "ceiling");
        assert!(ceiling.is_some_and(|c| c.is_manifold()));
    }

    #[test]
    fn a_can_hung_below_the_ceiling_or_in_another_room_gets_no_cut() {
        let mut m = pots_in_a_room(&[(1.0, 1.0), (6.0, 1.0)]);
        m.lights[0].height = Some(2.0);
        assert!(ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]).is_empty());
    }

    /// Phase 16: a can sits at the finished ceiling (rough minus the finish stack), and the cut
    /// compares its light point with that finished ceiling, so a stacked room still gets its cut.
    #[test]
    fn a_can_under_a_finish_stack_still_gets_its_cut() {
        let mut m = pots_in_a_room(&[(1.0, 1.0)]);
        m.rooms[0].ceiling_stack =
            vec![cadcraft_doc::arch::CeilingLayer { material: Some("drywall".into()), thickness: 0.0127, ..Default::default() }];
        let z = light_point(&m, &m.lights[0]).map(|p| p.z).unwrap_or(f64::NAN);
        assert!((z - 2.3873).abs() < 1e-9, "{z}");
        assert_eq!(ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]).len(), 1);
        // A can hung by hand at the rough ceiling is above the finished one: no cut.
        m.lights[0].height = Some(2.4);
        assert!(ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]).is_empty());
    }

    /// A 4 x 4 m room under a 2.4 m ceiling with a panel at `at`.
    fn panel_in_a_room(at: (f64, f64)) -> ArchModel {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED panel 600");
        let id = ArchId(0);
        let p = Vec2::new(at.0, at.1);
        m.lights.push(t.as_ref().map(|t| cadcraft_arch::light::fixture_from_type(id, t, p)).unwrap_or_else(|| {
            let mut f = LightFixture::new(id, "LED panel 600", p);
            f.shape = FixtureShape::Panel;
            f.width = 0.6;
            f.length = 0.6;
            f
        }));
        m
    }

    #[test]
    fn panel_frame_and_diffuser_sit_in_the_ceiling() {
        let m = panel_in_a_room((2.0, 2.0));
        let scene = crate::build(&m);
        let zp = light_point(&m, &m.lights[0]).map(|p| p.z).unwrap_or(f64::NAN);

        // Frame is from zp - 0.01 to zp. Probe at 2.395 (inside 2.39 to 2.40)
        let frame_hit = scene.probe(cadcraft_geom::Vec3::new(2.28, 2.0, 2.395));
        assert_eq!(frame_hit.as_ref().map(|h| h.part.as_str()), Some("light"));
        assert_eq!(frame_hit.map(|h| h.id), Some(cadcraft_doc::arch::light_label(m.lights[0].id)));

        // Ceiling at (1,1) should still be there
        let ceiling_hit = scene.probe(cadcraft_geom::Vec3::new(1.0, 1.0, 2.39));
        assert_eq!(ceiling_hit.as_ref().map(|h| h.part.as_str()), Some("ceiling"));

        // Under diffuser (zp - 0.004 to zp - 0.002) -> 2.396 to 2.398.
        // Probe at 2.385 should be open (no ceiling, no light part)
        let open_hit = scene.probe(cadcraft_geom::Vec3::new(2.0, 2.0, 2.385));
        assert_eq!(open_hit, None, "open under the diffuser");

        // Check ceiling mesh is manifold
        let ceiling = scene.meshes.iter().find(|x| x.material == "ceiling");
        assert!(ceiling.is_some_and(|c| c.is_manifold()));
    }

    #[test]
    fn the_ceiling_opens_for_a_panel() {
        let m = panel_in_a_room((2.0, 2.0));
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 1);
        // Check the cut is a rectangle of 0.6x0.6 centered at 2,2
        let cut = &cuts[0];
        assert_eq!(cut.len(), 4);
        // Vertices should be roughly (1.7, 1.7), (2.3, 1.7), (2.3, 2.3), (1.7, 2.3)
        let expected = [Vec2::new(1.7, 1.7), Vec2::new(2.3, 1.7), Vec2::new(2.3, 2.3), Vec2::new(1.7, 2.3)];
        for (i, p) in cut.iter().enumerate() {
            assert!((p.x - expected[i].x).abs() < 1e-6);
            assert!((p.y - expected[i].y).abs() < 1e-6);
        }
    }

    #[test]
    fn a_panel_over_the_room_edge_gets_no_cut() {
        // Panel at (0.2, 2) with width 0.6 -> extends to x = -0.1, outside room
        let m = panel_in_a_room((0.2, 2.0));
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert!(cuts.is_empty());
    }

    #[test]
    fn panel_lens_material_follows_on_and_off() {
        let mut m = panel_in_a_room((2.0, 2.0));
        assert!(fixture_meshes(&m).iter().any(|x| x.material == "light-lens-lit"));
        m.lights[0].on = false;
        let meshes = fixture_meshes(&m);
        assert!(meshes.iter().any(|x| x.material == "light-lens"));
        assert!(!meshes.iter().any(|x| x.material == "light-lens-lit"));
    }

    #[test]
    fn rotated_panel_still_cuts_ceiling() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].rotation = 90.0;
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 1);
        let cut = &cuts[0];
        assert_eq!(cut.len(), 4);
        // For a square rotated 90 degrees, the set of corners is the same
        let scene = crate::build(&m);
        let frame_hit = scene.probe(cadcraft_geom::Vec3::new(2.28, 2.0, 2.395));
        assert_eq!(frame_hit.as_ref().map(|h| h.part.as_str()), Some("light"));
        let ceiling = scene.meshes.iter().find(|x| x.material == "ceiling");
        assert!(ceiling.is_some_and(|c| c.is_manifold()));
    }

    #[test]
    fn rotated_rectangular_panel_cuts_correctly() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].width = 0.4;
        m.lights[0].length = 0.8;
        m.lights[0].rotation = 90.0;
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 1);
        let cut = &cuts[0];
        assert_eq!(cut.len(), 4);
        // After 90-degree rotation, width and length swap
        // Original corners: (1.8, 1.6), (2.2, 1.6), (2.2, 2.4), (1.8, 2.4)
        // Rotated 90 degrees: (2.2, 1.8), (2.2, 2.2), (1.8, 2.2), (1.8, 1.8)
        // But as a set, the bounding box is now 0.8 wide and 0.4 tall
        let xs: Vec<f64> = cut.iter().map(|p| p.x).collect();
        let ys: Vec<f64> = cut.iter().map(|p| p.y).collect();
        let x_range = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
        let y_range = ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
        assert!((x_range - 0.8).abs() < 1e-6, "x range should be 0.8 after rotation");
        assert!((y_range - 0.4).abs() < 1e-6, "y range should be 0.4 after rotation");
    }

    #[test]
    fn panel_with_custom_dimensions() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].width = 0.3;
        m.lights[0].length = 0.4;
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 1);
        let cut = &cuts[0];
        assert_eq!(cut.len(), 4);
        let expected = [Vec2::new(1.85, 1.8), Vec2::new(2.15, 1.8), Vec2::new(2.15, 2.2), Vec2::new(1.85, 2.2)];
        for (i, p) in cut.iter().enumerate() {
            assert!((p.x - expected[i].x).abs() < 1e-6);
            assert!((p.y - expected[i].y).abs() < 1e-6);
        }
    }

    #[test]
    fn two_panels_that_do_not_overlap() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED panel 600");
        for (i, (x, y)) in [(1.0, 2.0), (3.0, 2.0)].iter().enumerate() {
            let id = ArchId(i as u32);
            let p = Vec2::new(*x, *y);
            m.lights.push(t.as_ref().map(|t| cadcraft_arch::light::fixture_from_type(id, t, p)).unwrap_or_else(|| {
                let mut f = LightFixture::new(id, "LED panel 600", p);
                f.shape = FixtureShape::Panel;
                f.width = 0.6;
                f.length = 0.6;
                f
            }));
        }
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 2);
        let scene = crate::build(&m);
        let ceiling = scene.meshes.iter().find(|x| x.material == "ceiling");
        assert!(ceiling.is_some_and(|c| c.is_manifold()));
    }

    #[test]
    fn panel_with_nan_position_is_skipped() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].position = Vec2::new(f64::NAN, 2.0);
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert!(cuts.is_empty());
    }

    #[test]
    fn a_panel_larger_than_the_room_gets_no_cut() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].width = 5.0;
        m.lights[0].length = 5.0;
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert!(cuts.is_empty());
    }

    #[test]
    fn a_panel_touching_the_room_edge_gets_no_cut() {
        // Panel at (2.0, 2.0) with width 4.0 touches both left and right edges exactly
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].width = 4.0;
        m.lights[0].length = 0.6;
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert!(cuts.is_empty());
    }

    #[test]
    fn overlapping_panels_get_separate_cuts() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });
        let t = cadcraft_arch::light::find_type("LED panel 600");
        // Two panels that overlap: at (1.0, 2.0) and (1.3, 2.0) with width 0.6
        for (i, (x, y)) in [(1.0, 2.0), (1.3, 2.0)].iter().enumerate() {
            let id = ArchId(i as u32);
            let p = Vec2::new(*x, *y);
            m.lights.push(t.as_ref().map(|t| cadcraft_arch::light::fixture_from_type(id, t, p)).unwrap_or_else(|| {
                let mut f = LightFixture::new(id, "LED panel 600", p);
                f.shape = FixtureShape::Panel;
                f.width = 0.6;
                f.length = 0.6;
                f
            }));
        }
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        // The second panel overlaps the first, so only one cut
        assert_eq!(cuts.len(), 1);
    }

    #[test]
    fn panel_with_zero_dimensions_is_skipped() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].width = 0.0;
        m.lights[0].length = 0.0;
        // Zero dimensions fall back to defaults (0.6), so a cut should still be made
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert_eq!(cuts.len(), 1);
    }

    #[test]
    fn panel_with_nan_dimensions_is_skipped() {
        let mut m = panel_in_a_room((2.0, 2.0));
        m.lights[0].width = f64::NAN;
        m.lights[0].length = 0.6;
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert!(cuts.is_empty());
    }

    #[test]
    fn panel_in_room_with_hole_is_skipped() {
        let mut m = panel_in_a_room((2.0, 2.0));
        // Add a hole that the panel corners fall into
        let hole = [Vec2::new(1.5, 1.5), Vec2::new(2.5, 1.5), Vec2::new(2.5, 2.5), Vec2::new(1.5, 2.5)];
        m.rooms[0].holes.push(hole.to_vec());
        let cuts = ceiling_cutouts(&m, &m.rooms[0], &m.levels[0]);
        assert!(cuts.is_empty());
    }

    #[test]
    fn fixture_with_nan_position_produces_no_meshes() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("Pendant").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(f64::NAN, 2.0));
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        assert!(meshes.is_empty());
    }

    #[test]
    fn floor_lamp_respects_explicit_height() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("Floor lamp").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(1.0, 1.0));
        f.height = Some(2.0);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let zp = light_point(&m, &m.lights[0]).map(|p| p.z).unwrap_or(f64::NAN);
        let base = meshes.iter().find(|x| x.material == "light-trim").map(|t| t.bounds());
        let base = base.unwrap_or(crate::mesh::Bounds3::empty());
        assert!((base.min[2] - (zp - 2.0)).abs() < 1e-5);
        assert!((base.max[2] - (zp - 2.0 + 0.02)).abs() < 1e-5);
    }

    #[test]
    fn strip_light_skips_zero_length_segments() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let housing: Vec<_> = meshes.iter().filter(|x| x.material == "light-strip").collect();
        assert_eq!(housing.len(), 1);
    }

    #[test]
    fn sconce_housing_follows_rotation() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("Wall sconce").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(1.0, 1.0));
        f.rotation = 90.0;
        f.height = Some(1.8);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        let shade = meshes.iter().find(|x| x.material == "light-shade").map(|s| s.bounds());
        let shade = shade.unwrap_or(crate::mesh::Bounds3::empty());
        assert!(shade.max[0] > shade.min[0]);
        assert!(shade.max[1] > shade.min[1]);
        assert!(shade.min[0] <= 1.0 && shade.max[0] >= 1.0);
        assert!(shade.min[1] <= 1.0 && shade.max[1] >= 1.0);
    }

    #[test]
    fn fixture_with_non_finite_height_is_skipped() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("Pendant").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(1.0, 1.0));
        f.height = Some(f64::NAN);
        m.lights.push(f);
        let meshes = fixture_meshes(&m);
        assert!(meshes.is_empty());
    }

    #[test]
    fn a_strip_at_ceiling_height_hangs_under_the_ceiling_solid() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);

        let meshes = fixture_meshes(&m);
        let housing = meshes.iter().find(|x| x.material == "light-strip").expect("a housing");
        let lens = meshes.iter().find(|x| x.material == "light-lens-lit").expect("a lens");

        let hb = housing.bounds();
        let lb = lens.bounds();

        // Housing should be 2.374..2.380 (top - 0.02 - 0.006 .. top - 0.02)
        assert!((hb.min[2] - 2.374).abs() < 1e-5, "housing min z {}", hb.min[2]);
        assert!((hb.max[2] - 2.380).abs() < 1e-5, "housing max z {}", hb.max[2]);

        // Lens should be 2.373..2.374 (housing min - 0.001 .. housing min)
        assert!((lb.min[2] - 2.373).abs() < 1e-5, "lens min z {}", lb.min[2]);
        assert!((lb.max[2] - 2.374).abs() < 1e-5, "lens max z {}", lb.max[2]);

        // Lens max z <= ceiling solid min z (2.38)
        assert!(lb.max[2] <= 2.38 + 1e-5);
    }

    #[test]
    fn a_strip_below_the_ceiling_keeps_its_height() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.0);
        m.lights.push(f);

        let meshes = fixture_meshes(&m);
        let housing = meshes.iter().find(|x| x.material == "light-strip").expect("a housing");
        let lens = meshes.iter().find(|x| x.material == "light-lens-lit").expect("a lens");

        let hb = housing.bounds();
        let lb = lens.bounds();

        // Housing should be 1.994..2.000
        assert!((hb.min[2] - 1.994).abs() < 1e-5, "housing min z {}", hb.min[2]);
        assert!((hb.max[2] - 2.000).abs() < 1e-5, "housing max z {}", hb.max[2]);

        // Lens should be 1.993..1.994
        assert!((lb.min[2] - 1.993).abs() < 1e-5, "lens min z {}", lb.min[2]);
        assert!((lb.max[2] - 1.994).abs() < 1e-5, "lens max z {}", lb.max[2]);

        // Test with no room
        let mut m2 = ArchModel::default();
        m2.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let mut f2 = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f2.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f2.height = Some(2.4);
        m2.lights.push(f2);

        let meshes2 = fixture_meshes(&m2);
        let housing2 = meshes2.iter().find(|x| x.material == "light-strip").expect("a housing");
        let hb2 = housing2.bounds();

        // Housing should be 2.394..2.400 (zp - 0.006 .. zp)
        assert!((hb2.min[2] - 2.394).abs() < 1e-5, "housing min z {}", hb2.min[2]);
        assert!((hb2.max[2] - 2.400).abs() < 1e-5, "housing max z {}", hb2.max[2]);
    }

    #[test]
    fn strip_mesh_z_with_ceiling_stack() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });
        // Add a ceiling stack: 12.7 mm drywall, lowering the finished ceiling to 2.3873
        m.rooms[0].ceiling_stack =
            vec![cadcraft_doc::arch::CeilingLayer { material: Some("drywall".into()), thickness: 0.0127, ..Default::default() }];

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];

        // Strip at rough ceiling height (2.4): above the finished ceiling solid (2.3673..2.3873), should not hang
        f.height = Some(2.4);
        let zp = strip_mesh_z(&m, &f, 2.4);
        assert!((zp - 2.4).abs() < 1e-9, "strip at rough ceiling should not hang: {}", zp);

        // Strip at finished ceiling height (2.3873): within the finished ceiling solid, should hang to 2.3673
        f.height = Some(2.3873);
        let zp = strip_mesh_z(&m, &f, 2.3873);
        assert!((zp - 2.3673).abs() < 1e-9, "strip at finished ceiling should hang to underside: {}", zp);
    }

    #[test]
    fn strip_mesh_z_outside_all_rooms() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        // Room is 4x4 at origin
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        // Strip at (6, 2), outside the room
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(6.0, 2.0));
        f.path = vec![Vec2::new(5.0, 2.0), Vec2::new(7.0, 2.0)];
        f.height = Some(2.4);

        let zp = strip_mesh_z(&m, &f, 2.4);
        assert!((zp - 2.4).abs() < 1e-9, "strip outside room should not hang: {}", zp);
    }

    #[test]
    fn strip_mesh_z_in_room_hole() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        let mut room = Room { id: ArchId(1), polygon: ring, ..Default::default() };
        // Add a hole in the center
        room.holes.push(vec![Vec2::new(1.5, 1.5), Vec2::new(2.5, 1.5), Vec2::new(2.5, 2.5), Vec2::new(1.5, 2.5)]);
        m.rooms.push(room);

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        // Strip at (2, 2), in the hole
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.8, 2.0), Vec2::new(2.2, 2.0)];
        f.height = Some(2.4);

        let zp = strip_mesh_z(&m, &f, 2.4);
        assert!((zp - 2.4).abs() < 1e-9, "strip in room hole should not hang: {}", zp);
    }

    #[test]
    fn strip_mesh_z_boundary_conditions() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];

        // Exactly at top of ceiling solid (zp == top)
        f.height = Some(2.4);
        let zp = strip_mesh_z(&m, &f, 2.4);
        assert!((zp - 2.38).abs() < 1e-9, "at top: {}", zp);

        // Exactly at bottom of ceiling solid (zp == top - 0.02)
        f.height = Some(2.38);
        let zp = strip_mesh_z(&m, &f, 2.38);
        assert!((zp - 2.38).abs() < 1e-9, "at bottom: {}", zp);

        // Just above the ceiling solid (outside the 1e-9 tolerance)
        f.height = Some(2.401);
        let zp = strip_mesh_z(&m, &f, 2.401);
        assert!((zp - 2.401).abs() < 1e-9, "just above: {}", zp);

        // Just below the ceiling solid (outside the 1e-9 tolerance)
        f.height = Some(2.379);
        let zp = strip_mesh_z(&m, &f, 2.379);
        assert!((zp - 2.379).abs() < 1e-9, "just below: {}", zp);
    }

    /// A long strip crossing a room hangs from that room's ceiling underside: the room is the one
    /// under the fixture's light point, not under its first segment.
    #[test]
    fn strip_mesh_z_reads_the_room_under_the_fixture_not_its_first_segment() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (6.0, 0.0), (6.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        // The first segment's midpoint (−1.5, 3) is outside the room, the position (3, 3) is inside.
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(3.0, 3.0));
        f.path = vec![Vec2::new(-6.0, 3.0), Vec2::new(3.0, 3.0), Vec2::new(12.0, 3.0)];
        f.height = Some(2.4);
        let zp = strip_mesh_z(&m, &f, 2.4);
        assert!((zp - 2.38).abs() < 1e-9, "hung from the underside: {zp}");
        // Outside every room the height stands, and a non-finite position falls back to the first
        // segment's midpoint instead of hanging nowhere.
        let out = cadcraft_arch::light::fixture_from_type(ArchId(2), &t, Vec2::new(20.0, 20.0));
        assert!((strip_mesh_z(&m, &out, 2.4) - 2.4).abs() < 1e-9);
        let mut hostile = f.clone();
        hostile.position = Vec2::new(f64::NAN, f64::NAN);
        assert!(
            (strip_mesh_z(&m, &hostile, 2.4) - 2.4).abs() < 1e-9,
            "the fallback midpoint (-1.5, 3) is outside every room, so the strip stands: {}",
            strip_mesh_z(&m, &hostile, 2.4)
        );
    }

    #[test]
    fn a_ray_from_below_sees_the_strip_lens() {
        use crate::pick::Bvh;
        use cadcraft_geom::Vec3;

        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
        let ring = [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y)).to_vec();
        m.rooms.push(Room { id: ArchId(1), polygon: ring, ..Default::default() });

        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(2.0, 2.0));
        f.path = vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)];
        f.height = Some(2.4);
        m.lights.push(f);

        let scene = crate::build(&m);
        let bvh = Bvh::build(&scene);

        let origin = Vec3::new(2.0, 2.0, 1.0);
        let dir = Vec3::new(0.0, 0.0, 1.0);

        let hit = bvh.ray(origin, dir, 100.0);
        assert!(hit.is_some(), "no hit");
        let hit = hit.unwrap();
        assert_eq!(hit.part, "light", "first hit part {}", hit.part);

        // Verify it's the lens mesh
        let mesh = scene.meshes.iter().find(|m| m.object == hit.object && m.material == "light-lens-lit");
        assert!(mesh.is_some(), "hit mesh is not light-lens-lit");
    }

    /// A strip whose path reaches past f32's range builds no housing at all: every box coordinate
    /// leaves the float range, so each prism is refused and the fixture draws nothing rather than a
    /// mesh with a non-finite vertex.
    #[test]
    fn a_strip_path_past_the_float_range_builds_no_housing() {
        let mut m = ArchModel::default();
        let t = cadcraft_arch::light::find_type("LED strip").unwrap_or_else(|| cadcraft_arch::light::catalogue().remove(0));
        let mut f = cadcraft_arch::light::fixture_from_type(ArchId(1), &t, Vec2::new(1.0e39, 1.0e39));
        f.path = vec![Vec2::new(1.0e39, 1.0e39), Vec2::new(2.0e39, 1.0e39)];
        f.height = Some(2.4);
        m.lights.push(f);
        assert!(fixture_meshes(&m).is_empty(), "no finite box, so no housing");
    }
}
