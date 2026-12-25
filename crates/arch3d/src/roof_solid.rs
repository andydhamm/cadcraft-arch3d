//! The solid of a roof plane whose slope bends or breaks, or whose outline is not convex.
//!
//! The underside follows the plane's profile. The top lies the plane's thickness above it, measured
//! square to the slope, so the two bend at different distances from the eave: the plane is cut into
//! strips at both sets of bends, and the strips make one closed surface without faces between them.

use std::collections::HashMap;

use cadcraft_arch::roof_parts::part_where;
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::{RoofPlane, RoofProfile};
use cadcraft_geom::Vec2;

use crate::mesh::{Mesh, triangulate_simple};
use crate::planar::{PlaneZ, push_between, underside_plane};

/// Bends closer than this (metres) are one.
const SAME: f64 = 1e-6;

/// The top of a roof `thickness` thick over `under`: each stretch moved out square to itself, and the
/// stretches cut where they meet.
fn top_profile(under: &RoofProfile, thickness: f64) -> RoofProfile {
    let pts = &under.points;
    let slopes: Vec<f64> = pts.windows(2).map(|w| (w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).collect();
    let up = |k: f64| thickness * k.hypot(1.0);
    let (Some(first), Some(last), Some(k0), Some(k1)) = (pts.first(), pts.last(), slopes.first(), slopes.last()) else {
        return under.clone();
    };
    let mut points = vec![[first[0] - 1.0, first[1] - k0 + up(*k0)]];
    for (p, k) in pts.iter().skip(1).zip(slopes.windows(2)) {
        // Where the two moved stretches meet; straight on, that is right above the bend.
        let turn = k[0] - k[1];
        let shift = if turn.abs() < 1e-9 { 0.0 } else { (up(k[1]) - up(k[0])) / turn };
        points.push([p[0] + shift, p[1] + k[0] * shift + up(k[0])]);
    }
    points.push([last[0] + 1.0, last[1] + k1 + up(*k1)]);
    // Inside a bend tighter than the roof is thick the moved stretches run over each other.
    let mut kept: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for p in points {
        if kept.last().is_none_or(|q| p[0] > q[0] + 1e-9) {
            kept.push(p);
        }
    }
    RoofProfile { points: kept, smooth: under.smooth }
}

/// The slope of `profile` at `d`, eased from bend to bend on a curve.
fn slope_at(profile: &RoofProfile, d: f64, mid: f64) -> f64 {
    let pts = &profile.points;
    let slope = |i: usize| pts.get(i).zip(pts.get(i + 1)).map(|(a, b)| (b[1] - a[1]) / (b[0] - a[0]));
    let last = pts.len().saturating_sub(2);
    let i = pts.iter().skip(1).position(|p| mid < p[0]).unwrap_or(last).min(last);
    let own = slope(i).unwrap_or(0.0);
    if !profile.smooth {
        return own;
    }
    let before = i.checked_sub(1).and_then(slope).unwrap_or(own);
    let after = slope(i + 1).unwrap_or(own);
    let (a, b) = (pts.get(i).map_or(0.0, |p| p[0]), pts.get(i + 1).map_or(1.0, |p| p[0]));
    let t = ((d - a) / (b - a)).clamp(0.0, 1.0);
    (before + own) / 2.0 * (1.0 - t) + (own + after) / 2.0 * t
}

/// The length of `profile` from its first point to `d`.
fn run_length(profile: &RoofProfile, d: f64) -> f64 {
    let mut out = 0.0;
    for w in profile.points.windows(2) {
        let end = w[1][0].min(d);
        if end > w[0][0] {
            out += (end - w[0][0]) * ((w[1][1] - w[0][1]) / (w[1][0] - w[0][0])).hypot(1.0);
        }
    }
    out
}

/// The solid of `plane` with its profile, at an eave of `eave_z`; `None` when a number is not finite.
/// The texture runs along the eave and up the curve, in metres.
pub(crate) fn profiled(plane: &RoofPlane, eave_z: f64, material: &str, id: ArchId) -> Option<Mesh> {
    let under = plane.profile.as_ref().filter(|p| p.is_valid())?;
    if !(plane.thickness.is_finite() && plane.thickness >= 0.0) {
        return None;
    }
    between(plane, under, &top_profile(under, plane.thickness.max(1e-4)), eave_z, material, id)
}

/// A board `depth` high and `width` thick under the edge `a`-`b` of a plane with a profile, following it.
pub(crate) fn board(plane: &RoofPlane, (a, b): (Vec2, Vec2), (depth, width): (f64, f64), eave_z: f64, id: ArchId) -> Option<Mesh> {
    let over = plane.profile.as_ref().filter(|p| p.is_valid())?;
    let under = RoofProfile { points: over.points.iter().map(|p| [p[0], p[1] - depth]).collect(), smooth: over.smooth };
    let inward = (b - a).normalized().perp() * width;
    let strip = RoofPlane { ring: vec![a, b, b + inward, a + inward], ..plane.clone() };
    between(&strip, &under, over, eave_z, "fascia", id)
}

/// The solid over the ring of `plane` between the profiles `under` and `top`.
fn between(plane: &RoofPlane, under: &RoofProfile, top: &RoofProfile, eave_z: f64, material: &str, id: ArchId) -> Option<Mesh> {
    if !eave_z.is_finite() || plane.ring.len() < 3 || !plane.ring.iter().all(|p| p.is_finite()) {
        return None;
    }
    let [x0, y0, x1, y1] = plane.base_edge;
    let (base, dir) = (Vec2::new(x0, y0), Vec2::new(x1 - x0, y1 - y0).normalized());
    let from = |p: Vec2| plane.distance(p).map(|d| d - plane.eave_offset());
    let reach: Option<Vec<f64>> = plane.ring.iter().map(|p| from(*p)).collect();
    let (lo, hi) = reach?.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));

    let mut cuts: Vec<f64> = under.points.iter().chain(&top.points).map(|p| p[0]).filter(|d| *d > lo + SAME && *d < hi - SAME).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| *a - *b < SAME);
    let mut mesh = Mesh::new(material, id);
    mesh.level_elevation = eave_z;
    let mut skin = Skin { mesh: &mut mesh, borders: HashMap::new(), order: Vec::new() };
    let starts = std::iter::once(lo).chain(cuts.iter().copied());
    let ends = cuts.iter().copied().chain(std::iter::once(hi));
    for (s, e) in starts.zip(ends) {
        let mid = (s + e) / 2.0;
        let mut rings = vec![plane.ring.clone()];
        if s > lo {
            rings = rings.iter().flat_map(|r| part_where(r, |p| from(p).unwrap_or(0.0) - s)).collect();
        }
        if e < hi {
            rings = rings.iter().flat_map(|r| part_where(r, |p| e - from(p).unwrap_or(0.0))).collect();
        }
        for ring in rings {
            let mut corners = Vec::with_capacity(ring.len());
            for p in &ring {
                let d = from(*p)?;
                let u = (*p - base).dot(dir);
                let up = |k: f64, sign: f64| {
                    let n = k.hypot(1.0) * sign;
                    let across = dir.perp() * (-k / n);
                    [across.x as f32, across.y as f32, (1.0 / n) as f32]
                };
                let (zb, zt) = (eave_z + under.height(d)?, eave_z + top.height(d)?);
                corners.push(Corner {
                    at: *p,
                    z: [zb, zt.max(zb)],
                    normal: [up(slope_at(under, d, mid), -1.0), up(slope_at(top, d, mid), 1.0)],
                    uv: [[u, run_length(under, d)], [u, run_length(top, d)]],
                });
            }
            skin.strip(&corners);
        }
    }
    skin.sides(dir);
    (!mesh.indices.is_empty() && mesh.positions.iter().flatten().all(|v| v.is_finite())).then_some(mesh)
}

/// One corner of a strip: its place in plan, and height, normal and texture place below and on top.
struct Corner {
    at: Vec2,
    z: [f64; 2],
    normal: [[f32; 3]; 2],
    uv: [[f64; 2]; 2],
}

type Key = (i64, i64);

/// A closed surface being put together from strips.
struct Skin<'a> {
    mesh: &'a mut Mesh,
    /// How often each border of a strip was met, by its two ends.
    borders: HashMap<(Key, Key), usize>,
    /// The borders in order, with their heights: `(start, end, [bottom, top] at each)`.
    order: Vec<(Vec2, Vec2, [f64; 2], [f64; 2])>,
}

fn key(p: Vec2) -> Key {
    ((p.x * 1e5).round() as i64, (p.y * 1e5).round() as i64)
}

fn border(a: Vec2, b: Vec2) -> (Key, Key) {
    let (p, q) = (key(a), key(b));
    if p <= q { (p, q) } else { (q, p) }
}

impl Skin<'_> {
    fn vertex(&mut self, p: Vec2, z: f64, normal: [f32; 3], uv: [f64; 2]) -> u32 {
        let i = self.mesh.positions.len() as u32;
        self.mesh.positions.push([p.x as f32, p.y as f32, z as f32]);
        self.mesh.normals.push(normal);
        self.mesh.uvs.push([uv[0] as f32, uv[1] as f32]);
        i
    }

    /// The underside and the top of one strip.
    fn strip(&mut self, corners: &[Corner]) {
        let ring: Vec<Vec2> = corners.iter().map(|c| c.at).collect();
        let tris = triangulate_simple(&ring);
        for side in [0usize, 1] {
            let first = self.mesh.positions.len() as u32;
            for c in corners {
                self.vertex(c.at, c.z[side], c.normal[side], c.uv[side]);
            }
            for [a, b, c] in tris.iter().copied() {
                let t = if side == 0 { [a, c, b] } else { [a, b, c] };
                self.mesh.indices.extend(t.map(|i| first + i));
            }
        }
        for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
            if key(a.at) != key(b.at) {
                *self.borders.entry(border(a.at, b.at)).or_insert(0) += 1;
                self.order.push((a.at, b.at, a.z, b.z));
            }
        }
    }

    /// Upright faces along the borders only one strip has.
    fn sides(&mut self, dir: Vec2) {
        for (a, b, za, zb) in std::mem::take(&mut self.order) {
            if self.borders.get(&border(a, b)).copied() != Some(1) {
                continue;
            }
            let out = -(b - a).normalized().perp();
            let n = [out.x as f32, out.y as f32, 0.0];
            // Along an eave the texture runs with it; along a rake, across.
            let u = |p: Vec2| if (b - a).normalized().dot(dir).abs() > 0.5 { p.dot(dir) } else { p.dot(dir.perp()) };
            // Where the top lies on the underside the face ends in a point, or is not there.
            let (flat_a, flat_b) = (za[1] - za[0] < 1e-9, zb[1] - zb[0] < 1e-9);
            let mut face = vec![(a, za[0]), (b, zb[0])];
            face.extend((!flat_b).then_some((b, zb[1])));
            face.extend((!flat_a).then_some((a, za[1])));
            let face: Vec<u32> = face.into_iter().map(|(p, z)| self.vertex(p, z, n, [u(p), z])).collect();
            match face.as_slice() {
                [i, j, k] => self.mesh.indices.extend([i, j, k]),
                [i, j, k, l] => self.mesh.indices.extend([i, j, k, i, k, l]),
                _ => {}
            }
        }
    }
}

/// One closed solid of `pieces`, each a ring between two planes, that share their borders: no faces are left
/// between them. `None` when a number is not finite or nothing has a volume.
pub(crate) fn merged(pieces: &[(Vec<Vec2>, PlaneZ, PlaneZ)], material: &str, id: ArchId) -> Option<Mesh> {
    let mut mesh = Mesh::new(material, id);
    let mut skin = Skin { mesh: &mut mesh, borders: HashMap::new(), order: Vec::new() };
    let up = |z: &PlaneZ, sign: f64| {
        let n = (z.a * z.a + z.b * z.b + 1.0).sqrt() * sign;
        [(-z.a / n) as f32, (-z.b / n) as f32, (1.0 / n) as f32]
    };
    for (ring, under, top) in pieces {
        let corner = |p: &Vec2| {
            let zb = under.z_at(*p);
            Corner { at: *p, z: [zb, top.z_at(*p).max(zb)], normal: [up(under, -1.0), up(top, 1.0)], uv: [[p.x, p.y]; 2] }
        };
        let corners: Vec<Corner> = cadcraft_arch::poly::ensure_ccw(ring).iter().map(corner).collect();
        skin.strip(&corners);
    }
    skin.sides(Vec2::new(1.0, 0.0));
    (!mesh.indices.is_empty() && mesh.positions.iter().flatten().all(|v| v.is_finite())).then_some(mesh)
}

/// Whether a fan from the first point of the counter-clockwise `ring` covers it without folding.
pub(crate) fn fans(ring: &[Vec2]) -> bool {
    let Some(a) = ring.first() else { return false };
    ring.windows(2).skip(1).all(|w| (w[0] - *a).cross(w[1] - *a) > -1e-9)
}

/// The solid of a straight `plane` less `holes`, whatever the shape of its outline.
pub(crate) fn straight(plane: &RoofPlane, holes: &[Vec<Vec2>], eave_z: f64, material: &str, id: ArchId) -> Option<Mesh> {
    let under = underside_plane(&RoofPlane { eave_z, ..plane.clone() })?;
    let mut mesh = Mesh::new(material, id);
    mesh.level_elevation = eave_z;
    push_between(&mut mesh, &plane.ring, holes, under, under.offset(plane.thickness * plane.slope.hypot(1.0)));
    (!mesh.indices.is_empty()).then_some(mesh)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn plane(points: Vec<[f64; 2]>, smooth: bool) -> RoofPlane {
        let v = Vec2::new;
        RoofPlane {
            ring: vec![v(0.0, 0.0), v(10.0, 0.0), v(6.0, 4.0), v(4.0, 4.0)],
            base_edge: [0.0, 0.0, 10.0, 0.0],
            thickness: 0.2,
            eave_z: 2.4,
            profile: Some(RoofProfile { points, smooth }),
            ..RoofPlane::default()
        }
    }

    /// The volume a closed mesh holds, negative when it is inside out.
    fn volume(m: &Mesh) -> f64 {
        let p = |i: u32| m.positions[i as usize].map(f64::from);
        let sum = m.indices.chunks(3).map(|t| {
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        });
        sum.sum::<f64>() / 6.0
    }

    #[test]
    fn a_broken_plane_keeps_its_thickness_square_to_both_slopes() {
        // Slope 2 for the first metre, then 0.5.
        let p = plane(vec![[0.0, 0.0], [1.0, 2.0], [4.0, 3.5]], false);
        let top = top_profile(p.profile.as_ref().unwrap(), 0.2);
        let (steep, flat) = (0.2 * 5f64.sqrt(), 0.2 * 1.25f64.sqrt());
        assert!((top.height(0.2).unwrap() - (0.4 + steep)).abs() < 1e-9);
        assert!((top.height(3.0).unwrap() - (3.0 + flat)).abs() < 1e-9);
        // The two tops meet before the knee.
        let bend = 1.0 - (steep - flat) / 1.5;
        assert!((top.points[1][0] - bend).abs() < 1e-9, "{:?}", top.points);
        let m = profiled(&p, 2.4, "roof", ArchId(1)).unwrap();
        assert!(m.is_manifold());
        assert!(volume(&m) > 0.0);
        let hi = m.positions.iter().map(|q| q[2]).fold(f32::MIN, f32::max);
        assert!((f64::from(hi) - (2.4 + 3.5 + flat)).abs() < 1e-5, "{hi}");
    }

    #[test]
    fn a_curved_plane_is_one_closed_solid_with_easing_normals() {
        let arch = cadcraft_arch::roof_shape::arch_profile(4.0, 2.0, 0.0).unwrap();
        let p = plane(arch.points, true);
        let m = profiled(&p, 2.4, "roof", ArchId(1)).unwrap();
        assert!(m.is_manifold());
        assert!(volume(&m) > 0.0);
        // At the crown the top faces straight up.
        let crown = m.positions.iter().zip(&m.normals).filter(|(q, n)| (q[1] - 4.0).abs() < 1e-4 && n[2] > 0.5);
        assert!(crown.clone().count() > 0);
        assert!(crown.into_iter().all(|(_, n)| n[2] > 0.99), "a normal at the crown leans");
        for (q, n) in m.positions.iter().zip(&m.normals) {
            assert!((n.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-4, "{q:?} {n:?}");
        }
    }

    #[test]
    fn an_unusable_plane_has_no_solid() {
        let good = plane(vec![[0.0, 0.0], [4.0, 2.0]], false);
        assert!(profiled(&good, 2.4, "roof", ArchId(1)).is_some());
        assert!(profiled(&good, f64::NAN, "roof", ArchId(1)).is_none());
        assert!(profiled(&plane(vec![[0.0, 0.0]], false), 2.4, "roof", ArchId(1)).is_none());
        let line = RoofPlane { base_edge: [0.0; 4], ..good.clone() };
        assert!(profiled(&line, 2.4, "roof", ArchId(1)).is_none());
        let nan = RoofPlane { ring: vec![Vec2::new(f64::NAN, 0.0); 3], ..good };
        assert!(profiled(&nan, 2.4, "roof", ArchId(1)).is_none());
    }
}
