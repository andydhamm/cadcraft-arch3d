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

use crate::mesh::{Mesh, triangulate_simple, triangulate_with_holes};
use crate::planar::{PlaneZ, push_between, underside_plane};

/// Bends closer than this (metres) are one.
const SAME: f64 = 1e-6;
/// Heights closer than this (metres) are one.
const FLAT: f64 = 1e-9;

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

/// A height over the plan.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Height {
    Plane(PlaneZ),
    Bent(Bent),
}

/// The height of a plane with a profile: how far a place lies from the eave's line says how high it is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Bent {
    base: Vec2,
    dir: Vec2,
    /// From the base edge to the eave's line, where the profile starts.
    over: f64,
    eave_z: f64,
    profile: RoofProfile,
}

impl Bent {
    fn from(&self, p: Vec2) -> f64 {
        self.dir.cross(p - self.base) - self.over
    }
}

impl Height {
    /// The underside of `plane` at an eave of `eave_z`.
    pub(crate) fn under(plane: &RoofPlane, eave_z: f64) -> Option<Height> {
        let Some(profile) = &plane.profile else {
            return underside_plane(&RoofPlane { ring: Vec::new(), eave_z, ..plane.clone() }).map(Height::Plane);
        };
        let [x0, y0, x1, y1] = plane.base_edge;
        let (base, dir) = (Vec2::new(x0, y0), Vec2::new(x1 - x0, y1 - y0).normalized());
        let usable = profile.is_valid() && eave_z.is_finite() && base.is_finite() && dir.is_finite() && dir != Vec2::ZERO;
        usable.then(|| Height::Bent(Bent { base, dir, over: plane.eave_offset(), eave_z, profile: profile.clone() }))
    }

    /// The top of a roof `thickness` thick, measured square to its slope, over this underside.
    pub(crate) fn thick(&self, thickness: f64) -> Height {
        match self {
            Height::Plane(z) => Height::Plane(z.offset(thickness * z.a.hypot(z.b).hypot(1.0))),
            Height::Bent(b) => Height::Bent(Bent { profile: top_profile(&b.profile, thickness), ..b.clone() }),
        }
    }

    /// This height moved up by `dz`.
    pub(crate) fn raised(&self, dz: f64) -> Height {
        match self {
            Height::Plane(z) => Height::Plane(z.offset(dz)),
            Height::Bent(b) => Height::Bent(Bent { eave_z: b.eave_z + dz, ..b.clone() }),
        }
    }

    pub(crate) fn z(&self, p: Vec2) -> Option<f64> {
        let z = match self {
            Height::Plane(z) => z.z_at(p),
            Height::Bent(b) => b.eave_z + b.profile.height(b.from(p))?,
        };
        z.is_finite().then_some(z)
    }

    /// Up from the surface at `p`, in the stretch of a profile that holds `mid`.
    fn normal(&self, p: Vec2, mid: f64) -> [f64; 3] {
        let [x, y] = match self {
            Height::Plane(z) => [-z.a, -z.b],
            Height::Bent(b) => {
                let n = b.dir.perp() * -slope_at(&b.profile, b.from(p), mid);
                [n.x, n.y]
            }
        };
        let len = x.hypot(y).hypot(1.0);
        [x / len, y / len, 1.0 / len]
    }

    /// The place of `p` in the texture, in metres: along the eave and up the curve of a profile.
    fn uv(&self, p: Vec2) -> [f64; 2] {
        match self {
            Height::Plane(_) => [p.x, p.y],
            Height::Bent(b) => [(p - b.base).dot(b.dir), run_length(&b.profile, b.from(p))],
        }
    }

    fn bent(&self) -> Option<&Bent> {
        match self {
            Height::Plane(_) => None,
            Height::Bent(b) => Some(b),
        }
    }
}

/// What stands over one ring of the plan less its holes, between two heights.
#[derive(Clone, Debug)]
pub(crate) struct RoofBlock {
    pub ring: Vec<Vec2>,
    pub holes: Vec<Vec<Vec2>>,
    pub under: Height,
    pub top: Height,
}

impl RoofBlock {
    pub(crate) fn new(ring: Vec<Vec2>, under: Height, top: Height) -> RoofBlock {
        RoofBlock { ring, holes: Vec::new(), under, top }
    }
}

/// The solid of `plane` with its profile, at an eave of `eave_z`; `None` when a number is not finite.
/// The texture runs along the eave and up the curve, in metres.
pub(crate) fn profiled(plane: &RoofPlane, eave_z: f64, material: &str, id: ArchId) -> Option<Mesh> {
    if !(plane.thickness.is_finite() && plane.thickness >= 0.0) || plane.profile.is_none() {
        return None;
    }
    let under = Height::under(plane, eave_z)?;
    let top = under.thick(plane.thickness.max(1e-4));
    let mut mesh = solid(&[RoofBlock::new(plane.ring.clone(), under, top)], material, id)?;
    mesh.level_elevation = eave_z;
    Some(mesh)
}

/// One closed solid of `blocks`, which may share borders and do not overlap: no faces are left between them, and
/// where one hangs lower than the next its side shows. `None` when a number is not finite or nothing has a volume.
pub(crate) fn solid(blocks: &[RoofBlock], material: &str, id: ArchId) -> Option<Mesh> {
    if !blocks.iter().all(|b| b.ring.len() >= 3 && b.ring.iter().chain(b.holes.iter().flatten()).all(|p| p.is_finite())) {
        return None;
    }
    let profiles = || blocks.iter().flat_map(|b| [&b.under, &b.top]).filter_map(Height::bent);
    let mut parts: Vec<Part<'_>> = Vec::with_capacity(blocks.len());
    for block in blocks {
        // The blocks of one plane are cut alike, so that their borders match.
        let frame = [&block.under, &block.top].into_iter().find_map(Height::bent);
        let own = profiles().filter(|b| frame.is_some_and(|f| f.base == b.base && f.dir == b.dir));
        let mut cuts: Vec<f64> = own.flat_map(|b| &b.profile.points).map(|p| p[0]).collect();
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| *a - *b < SAME);
        parts.extend(strips(block, frame, &cuts));
    }
    snap(&mut parts);
    weld(&mut parts);

    let mut mesh = Mesh::new(material, id);
    let mut skin = Skin { mesh: &mut mesh, borders: HashMap::new(), order: Vec::new() };
    for part in &parts {
        skin.part(part)?;
    }
    skin.sides(profiles().next().map_or(Vec2::new(1.0, 0.0), |b| b.dir));
    (!mesh.indices.is_empty() && mesh.positions.iter().flatten().all(|v| v.is_finite())).then_some(mesh)
}

/// Whether a block of `a` and one of `b` lie on the two sides of one border.
pub(crate) fn meet(a: &[RoofBlock], b: &[RoofBlock]) -> bool {
    let borders = |s: &[RoofBlock]| -> Vec<(Vec2, Vec2)> {
        s.iter().flat_map(|b| b.ring.iter().copied().zip(b.ring.iter().copied().cycle().skip(1))).filter(|(p, q)| !p.near(*q, SAME)).collect()
    };
    let other = borders(b);
    borders(a).iter().any(|(p, q)| other.iter().any(|(r, s)| p.near(*s, SAME) && q.near(*r, SAME)))
}

/// A block, or one stretch of it between two bends.
struct Part<'a> {
    of: &'a RoofBlock,
    ring: Vec<Vec2>,
    holes: Vec<Vec<Vec2>>,
    mid: f64,
}

/// `block` cut at every bend of the profiles, so that each part has one slope below and one on top.
fn strips<'a>(block: &'a RoofBlock, frame: Option<&Bent>, cuts: &[f64]) -> Vec<Part<'a>> {
    let whole = cadcraft_arch::poly::ensure_ccw(&block.ring);
    let Some(frame) = frame else { return vec![Part { of: block, ring: whole, holes: block.holes.clone(), mid: 0.0 }] };
    let (lo, hi) = whole.iter().map(|p| frame.from(*p)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), d| (lo.min(d), hi.max(d)));
    let inner: Vec<f64> = cuts.iter().copied().filter(|d| *d > lo + SAME && *d < hi - SAME).collect();
    let starts = std::iter::once(lo).chain(inner.iter().copied());
    let ends = inner.iter().copied().chain(std::iter::once(hi));
    let mut out = Vec::with_capacity(inner.len() + 1);
    for (s, e) in starts.zip(ends) {
        let mut rings = vec![whole.clone()];
        if s > lo {
            rings = rings.iter().flat_map(|r| part_where(r, |p| frame.from(p) - s)).collect();
        }
        if e < hi {
            rings = rings.iter().flat_map(|r| part_where(r, |p| e - frame.from(p))).collect();
        }
        // A hole is cut out of each strip it lies in, at the strip's own bounds: the
        // strip's ring less the hole, in as many pieces as the hole cuts it into.
        out.extend(rings.into_iter().flat_map(|ring| crate::roof_edge::less(&ring, &block.holes)).map(|ring| Part {
            of: block,
            ring,
            holes: Vec::new(),
            mid: (s + e) / 2.0,
        }));
    }
    out
}

/// Make one point of all that lie closer than [`SAME`], so that the borders the parts share are the same to the bit.
fn snap(parts: &mut [Part<'_>]) {
    const CELL: f64 = 1e-5;
    let mut seen: HashMap<(i64, i64), Vec<Vec2>> = HashMap::new();
    let points = parts.iter_mut().flat_map(|p| p.ring.iter_mut().chain(p.holes.iter_mut().flatten()));
    for p in points {
        // Adding 0 makes 0 of -0.
        *p = *p + Vec2::ZERO;
        let (x, y) = ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64);
        let around = (-1..=1).flat_map(|i| (-1..=1).map(move |j| (x.saturating_add(i), y.saturating_add(j))));
        let found = around.filter_map(|c| seen.get(&c)).flatten().find(|q| q.near(*p, SAME)).copied();
        match found {
            Some(q) => *p = q,
            None => seen.entry((x, y)).or_default().push(*p),
        }
    }
}

/// Give the parts the same points on the borders they share: a corner of one that lies on the side of another
/// becomes a corner of both.
fn weld(parts: &mut [Part<'_>]) {
    if parts.len() < 2 {
        return;
    }
    let all: Vec<Vec2> = parts.iter().flat_map(|p| p.ring.iter().copied()).collect();
    for part in parts {
        let mut ring: Vec<Vec2> = Vec::with_capacity(part.ring.len());
        for (a, b) in part.ring.iter().zip(part.ring.iter().cycle().skip(1)) {
            ring.push(*a);
            let (len, dir) = (a.dist(*b), (*b - *a).normalized());
            let along = |p: &Vec2| (*p - *a).dot(dir);
            let on = |p: &&Vec2| along(p) > 1e-5 && along(p) < len - 1e-5 && dir.cross(**p - *a).abs() < SAME;
            let mut between: Vec<Vec2> = all.iter().filter(on).copied().collect();
            between.sort_by(|p, q| along(p).total_cmp(&along(q)));
            between.dedup_by(|p, q| p.near(*q, 1e-5));
            ring.extend(between);
        }
        part.ring = ring;
    }
}

/// One corner of a part: its place in plan and its height below and on top.
#[derive(Clone, Copy)]
struct Corner {
    at: Vec2,
    z: [f64; 2],
}

type Key = (u64, u64);

/// A closed surface being put together from parts.
struct Skin<'a> {
    mesh: &'a mut Mesh,
    /// The sides of the parts on each border, by its two ends, as places in `order`.
    borders: HashMap<(Key, Key), Vec<usize>>,
    order: Vec<(Corner, Corner)>,
}

fn key(p: Vec2) -> Key {
    (p.x.to_bits(), p.y.to_bits())
}

fn border(a: Vec2, b: Vec2) -> (Key, Key) {
    let (p, q) = (key(a), key(b));
    if p <= q { (p, q) } else { (q, p) }
}

impl Skin<'_> {
    fn vertex(&mut self, p: Vec2, z: f64, normal: [f64; 3], uv: [f64; 2]) -> u32 {
        let i = self.mesh.positions.len() as u32;
        self.mesh.positions.push([p.x as f32, p.y as f32, z as f32]);
        self.mesh.normals.push(normal.map(|v| v as f32));
        self.mesh.uvs.push([uv[0] as f32, uv[1] as f32]);
        i
    }

    /// The underside and the top of one part.
    fn part(&mut self, part: &Part<'_>) -> Option<()> {
        let (under, top) = (&part.of.under, &part.of.top);
        let corner = |p: Vec2| {
            let (zb, zt) = (under.z(p)?, top.z(p)?);
            Some(Corner { at: p, z: [zb, zt.max(zb)] })
        };
        let holes = &part.holes;
        let cut = if holes.is_empty() { None } else { Some(triangulate_with_holes(&part.ring, holes)?) };
        let (ring, tris) = cut.unwrap_or_else(|| (part.ring.clone(), triangulate_simple(&part.ring)));
        let corners: Vec<Corner> = ring.iter().map(|p| corner(*p)).collect::<Option<_>>()?;
        for (side, height, sign) in [(0usize, under, -1.0), (1, top, 1.0)] {
            let first = self.mesh.positions.len() as u32;
            for c in &corners {
                self.vertex(c.at, c.z[side], height.normal(c.at, part.mid).map(|v| v * sign), height.uv(c.at));
            }
            for [a, b, c] in tris.iter().copied() {
                let t = if side == 0 { [a, c, b] } else { [a, b, c] };
                self.mesh.indices.extend(t.map(|i| first + i));
            }
        }
        // Holes run the other way round, with the solid on their left.
        let holes = holes.iter().map(|h| cadcraft_arch::poly::ensure_ccw(h).into_iter().rev().collect::<Vec<Vec2>>());
        for ring in std::iter::once(part.ring.clone()).chain(holes) {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if key(*a) != key(*b) {
                    self.borders.entry(border(*a, *b)).or_default().push(self.order.len());
                    self.order.push((corner(*a)?, corner(*b)?));
                }
            }
        }
        Some(())
    }

    /// Upright faces along the borders only one part has, and down the steps between two.
    fn sides(&mut self, dir: Vec2) {
        let order = std::mem::take(&mut self.order);
        // The faces, and the heights a step puts between the ends of the faces beside it.
        let mut faces: Vec<(Corner, Corner)> = Vec::with_capacity(order.len());
        let mut steps: HashMap<Key, Vec<f64>> = HashMap::new();
        for (i, (a, b)) in order.iter().enumerate() {
            let mates = self.borders.get(&border(a.at, b.at)).map_or(&[][..], Vec::as_slice);
            let other = mates.iter().find(|j| **j != i).and_then(|j| order.get(*j)).filter(|_| mates.len() == 2);
            let Some((c, d)) = other else {
                if mates.len() == 1 {
                    faces.push((*a, *b));
                }
                continue;
            };
            // The neighbour runs along the border the other way: this part's side shows below it and above it.
            let below = |mine: &Corner, its: &Corner| Corner { at: mine.at, z: [mine.z[0], its.z[0].clamp(mine.z[0], mine.z[1])] };
            let above = |mine: &Corner, its: &Corner| Corner { at: mine.at, z: [its.z[1].clamp(mine.z[0], mine.z[1]), mine.z[1]] };
            for (p, q) in [(below(a, d), below(b, c)), (above(a, d), above(b, c))] {
                if p.z[1] - p.z[0] > FLAT || q.z[1] - q.z[0] > FLAT {
                    faces.push((p, q));
                    for k in [p, q] {
                        steps.entry(key(k.at)).or_default().extend(k.z);
                    }
                }
            }
        }
        for (a, b) in faces {
            self.side(a, b, dir, &steps);
        }
    }

    /// The upright face from `a` to `b`.
    fn side(&mut self, a: Corner, b: Corner, dir: Vec2, steps: &HashMap<Key, Vec<f64>>) {
        let run = (b.at - a.at).normalized();
        let out = -run.perp();
        // Along an eave the texture runs with it; along a rake, across.
        let u = |p: Vec2| if run.dot(dir).abs() > 0.5 { p.dot(dir) } else { p.dot(dir.perp()) };
        // Up each end, with the heights of the steps that end there. Where the top lies on the underside the face
        // ends in a point.
        let ends = [a, b].map(|c| {
            let within = |z: &&f64| **z > c.z[0] + FLAT && **z < c.z[1] - FLAT;
            let mut zs: Vec<f64> = steps.get(&key(c.at)).into_iter().flatten().filter(within).copied().collect();
            zs.push(c.z[0]);
            zs.extend((c.z[1] - c.z[0] >= FLAT).then_some(c.z[1]));
            zs.sort_by(f64::total_cmp);
            zs.dedup_by(|p, q| *p - *q < FLAT);
            zs
        });
        let [left, right] = ends.map(|zs| (zs.len(), zs));
        let mut up = |p: Vec2, zs: &[f64]| -> Vec<u32> { zs.iter().map(|z| self.vertex(p, *z, [out.x, out.y, 0.0], [u(p), *z])).collect() };
        let (l, r) = (up(a.at, &left.1), up(b.at, &right.1));
        let share = |i: usize, n: usize| i as f64 / (n.max(2) - 1) as f64;
        let (mut i, mut j) = (0, 0);
        while let (Some(p), Some(q)) = (l.get(i), r.get(j)) {
            match (l.get(i + 1), r.get(j + 1)) {
                (above, Some(t)) if above.is_none() || share(j + 1, right.0) <= share(i + 1, left.0) => {
                    self.mesh.indices.extend([*p, *q, *t]);
                    j += 1;
                }
                (Some(t), _) => {
                    self.mesh.indices.extend([*p, *q, *t]);
                    i += 1;
                }
                _ => break,
            }
        }
    }
}

/// [`solid`] of `pieces`, each a ring between two planes.
pub(crate) fn merged(pieces: &[(Vec<Vec2>, PlaneZ, PlaneZ)], material: &str, id: ArchId) -> Option<Mesh> {
    let block = |(ring, under, top): &(Vec<Vec2>, PlaneZ, PlaneZ)| RoofBlock::new(ring.clone(), Height::Plane(*under), Height::Plane(*top));
    solid(&pieces.iter().map(block).collect::<Vec<_>>(), material, id)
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
    fn a_profiled_plane_takes_a_hole_across_a_bend() {
        // Slope 2 for the first metre, then 0.5: the hole at y 0.5..2.0 crosses the bend at y = 1.
        let p = plane(vec![[0.0, 0.0], [1.0, 2.0], [4.0, 3.5]], false);
        let under = Height::under(&p, 2.4).unwrap();
        let top = under.thick(p.thickness);
        let hole = vec![Vec2::new(3.5, 0.5), Vec2::new(5.5, 0.5), Vec2::new(5.5, 2.0), Vec2::new(3.5, 2.0)];
        let whole = solid(&[RoofBlock::new(p.ring.clone(), under.clone(), top.clone())], "roof", ArchId(1)).unwrap();
        let cut = solid(&[RoofBlock { holes: vec![hole.clone()], ..RoofBlock::new(p.ring, under, top) }], "roof", ArchId(1)).unwrap();
        assert!(cut.is_manifold(), "a profiled plane with a hole is closed");
        assert!(volume(&cut) < volume(&whole) - 0.1, "the hole takes roof out: {} vs {}", volume(&cut), volume(&whole));
        assert!(
            cut.positions.iter().any(|q| (f64::from(q[0]) - 3.5).abs() < 1e-4 && (f64::from(q[1]) - 0.5).abs() < 1e-4),
            "the hole's corner stands in the mesh"
        );
    }

    #[test]
    fn a_hole_across_both_bends_leaves_no_long_sliver() {
        // Slope 2 then 0.5: the underside bends at y = 1 and the top at y = 0.88, so
        // the strip between them is narrow. A dormer's hole crosses both bends.
        let p = plane(vec![[0.0, 0.0], [1.0, 2.0], [4.0, 3.5]], false);
        let under = Height::under(&p, 2.4).unwrap();
        let top = under.thick(p.thickness);
        let hole = vec![
            Vec2::new(3.8, 0.9),
            Vec2::new(4.0, 0.96),
            Vec2::new(4.0, 0.6),
            Vec2::new(6.0, 0.6),
            Vec2::new(6.0, 0.96),
            Vec2::new(6.2, 0.9),
            Vec2::new(6.2, 1.133),
            Vec2::new(6.0, 1.193),
            Vec2::new(5.755, 1.267),
            Vec2::new(5.0, 1.914),
            Vec2::new(4.245, 1.267),
            Vec2::new(4.0, 1.193),
            Vec2::new(3.8, 1.133),
        ];
        let cut = solid(&[RoofBlock { holes: vec![hole], ..RoofBlock::new(p.ring, under, top) }], "roof", ArchId(1)).unwrap();
        assert!(cut.is_manifold());
        let p = |i: u32| cut.positions[i as usize].map(f64::from);
        for t in cut.indices.chunks(3) {
            let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
            let (ab, ac) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let area = 0.5
                * ((ab[1] * ac[2] - ab[2] * ac[1]).powi(2) + (ab[2] * ac[0] - ab[0] * ac[2]).powi(2) + (ab[0] * ac[1] - ab[1] * ac[0]).powi(2))
                    .sqrt();
            let longest =
                [ab, ac, [c[0] - b[0], c[1] - b[1], c[2] - b[2]]].iter().map(|v| v.iter().map(|x| x * x).sum::<f64>().sqrt()).fold(0.0, f64::max);
            assert!(!(longest > 1.0 && area < 0.01), "a long thin triangle {a:?} {b:?} {c:?} (area {area})");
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
