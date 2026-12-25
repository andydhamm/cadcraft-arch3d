//! A roof as the rest of the building sees it: straight planes only.
//!
//! A plane with a profile (gambrel, mansard, arched, curved) is stored as one plane. Walls, ceilings
//! and plan labels need it in straight strips, which is what [`strips`] and [`straight`] give.

use std::borrow::Cow;
use std::cell::RefCell;

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{Dormer, PlanePart, Roof, RoofPlane};
use cadcraft_geom::Vec2;

use crate::dormer::{Built, standing_in};

/// The straight strips of `plane`, from its eave up: itself when it has no profile, none when its
/// profile or base edge is unusable. Each strip's base edge is its own lower line, as long as the strip.
pub fn strips(plane: &RoofPlane) -> Vec<RoofPlane> {
    let Some(profile) = &plane.profile else { return vec![plane.clone()] };
    let [x0, y0, x1, y1] = plane.base_edge;
    let (a, b) = (Vec2::new(x0, y0), Vec2::new(x1, y1));
    let dir = (b - a).normalized();
    if !profile.is_valid() || dir == Vec2::ZERO || !plane.ring.iter().all(|p| p.is_finite()) {
        return Vec::new();
    }
    let along = plane.ring.iter().map(|p| (*p - a).dot(dir));
    let (lo, hi) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), u| (lo.min(u), hi.max(u)));
    let from = |p: Vec2| plane.distance(p).unwrap_or(0.0) - plane.eave_offset();
    let last = profile.points.len().saturating_sub(2);
    let mut out = Vec::new();
    for (i, w) in profile.points.windows(2).enumerate() {
        let (s, t) = (w[0], w[1]);
        let mut rings = vec![plane.ring.clone()];
        // The first and last strip take what lies past the ends of the profile.
        if i > 0 {
            rings = rings.iter().flat_map(|r| part_where(r, |p| from(p) - s[0])).collect();
        }
        if i < last {
            rings = rings.iter().flat_map(|r| part_where(r, |p| t[0] - from(p))).collect();
        }
        let line = a + dir.perp() * (s[0] + plane.eave_offset());
        let (p, q) = (line + dir * lo, line + dir * hi);
        out.extend(rings.into_iter().map(|ring| RoofPlane {
            projected_area: crate::poly::ring_area(&ring).abs(),
            ring,
            slope: (t[1] - s[1]) / (t[0] - s[0]),
            base_edge: [p.x, p.y, q.x, q.y],
            overhang: 0.0,
            eave_z: plane.eave_z + s[1],
            profile: None,
            part: PlanePart::Strip,
            ..plane.clone()
        }));
    }
    out
}

/// The parts of the simple `ring` where `side` (linear over the plan) is not negative: several when the
/// line cuts it more than twice.
pub fn part_where(ring: &[Vec2], side: impl Fn(Vec2) -> f64) -> Vec<Vec<Vec2>> {
    let inside = |v: f64| v >= -1e-9;
    let s: Vec<f64> = ring.iter().map(|p| side(*p)).collect();
    if s.iter().all(|v| inside(*v)) {
        return vec![ring.to_vec()];
    }
    let Some(first) = s.iter().position(|v| !inside(*v)) else { return Vec::new() };
    // Walk once round from a point outside: each chain runs from where the ring comes in to where it
    // goes out again.
    let n = ring.len();
    let mut chains: Vec<Vec<Vec2>> = Vec::new();
    for k in 0..n {
        let (i, j) = ((first + k) % n, (first + k + 1) % n);
        let (Some((p, sp)), Some((q, sq))) = (ring.get(i).zip(s.get(i)), ring.get(j).zip(s.get(j))) else { return Vec::new() };
        let cross = || *p + (*q - *p) * (*sp / (*sp - *sq)).clamp(0.0, 1.0);
        match (inside(*sp), inside(*sq)) {
            (false, true) => chains.push(vec![cross(), *q]),
            (true, false) => chains.last_mut().into_iter().for_each(|c| c.push(cross())),
            (true, true) => chains.last_mut().into_iter().for_each(|c| c.push(*q)),
            (false, false) => {}
        }
    }
    // The line runs inside the ring between every other pair of crossings.
    let ends: Vec<(Vec2, Vec2)> = chains.iter().filter_map(|c| Some((*c.first()?, *c.last()?))).collect();
    if ends.len() != chains.len() {
        return Vec::new();
    }
    let dir = ends.iter().flat_map(|(p, q)| [*p, *q]).fold((Vec2::ZERO, 0.0), |best: (Vec2, f64), p| {
        let d = p - ends.first().map_or(p, |e| e.0);
        if d.len() > best.1 { (d, d.len()) } else { best }
    });
    let place = |p: Vec2| (p - ends.first().map_or(p, |e| e.0)).dot(dir.0);
    let mut order: Vec<(f64, usize, bool)> = Vec::with_capacity(ends.len() * 2);
    for (c, (p, q)) in ends.iter().enumerate() {
        order.push((place(*p), c, true));
        order.push((place(*q), c, false));
    }
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mate = |c: usize| -> Option<usize> {
        let k = order.iter().position(|(_, x, start)| *x == c && !start)?;
        order.get(k ^ 1).filter(|(_, _, start)| *start).map(|(_, x, _)| *x)
    };
    let mut used = vec![false; chains.len()];
    let mut out = Vec::new();
    for start in 0..chains.len() {
        let mut part: Vec<Vec2> = Vec::new();
        let mut c = start;
        while used.get(c) == Some(&false) {
            if let Some(u) = used.get_mut(c) {
                *u = true;
            }
            part.extend(chains.get(c).into_iter().flatten().copied());
            match mate(c) {
                Some(next) => c = next,
                None => break,
            }
        }
        let part = crate::roof_shape::clean(part);
        if !part.is_empty() {
            out.push(part);
        }
    }
    out
}

/// The stretches of a plane's base edge its outline lies on, each running with the slope on its left. A slope over
/// a plan with a corner cut out can have several, or none.
pub fn eave_stretches(plane: &RoofPlane) -> Vec<[f64; 4]> {
    let [x0, y0, x1, y1] = plane.base_edge;
    let base = [Vec2::new(x0, y0), Vec2::new(x1, y1)];
    let dir = base[1] - base[0];
    let on = crate::roof_shape::shared(&base, &plane.ring).filter(|(p, q)| (*q - *p).dot(dir) > 0.0);
    on.map(|(p, q)| [p.x, p.y, q.x, q.y]).collect()
}

/// `model` with every plane that has a profile in straight strips; borrowed when there is none.
pub fn straight(model: &ArchModel) -> Cow<'_, ArchModel> {
    if !model.roofs.iter().any(|r| r.planes.iter().any(|p| p.profile.is_some())) {
        return Cow::Borrowed(model);
    }
    let mut out = model.clone();
    for r in &mut out.roofs {
        r.planes = r.planes.iter().flat_map(strips).collect();
    }
    Cow::Owned(out)
}

/// The roofs of `level` as a ceiling under them follows them: straight planes, open where a dormer
/// stands, with the dormer's own roof over the opening. Only the dormers over the box round `near` are opened:
/// a room or a wall has nothing of the others.
///
/// Every room and every wall of a level asks for them, and dormers are slow to work out, so the last ones worked
/// out are kept for as long as the roofs and the dormers stay the same.
pub fn ceiling_roofs(model: &ArchModel, level: u32, near: &[Vec2]) -> Vec<Roof> {
    if model.dormers.is_empty() {
        return opened(model, level, &[], near);
    }
    LAST.with_borrow_mut(|last| {
        if last.dormers != model.dormers || last.roofs != model.roofs {
            *last = Last { roofs: model.roofs.clone(), dormers: model.dormers.clone(), built: standing_in(model) };
        }
        opened(model, level, &last.built, near)
    })
}

thread_local! {
    static LAST: RefCell<Last> = RefCell::default();
}

/// The dormers that stand in one set of roofs.
#[derive(Default)]
struct Last {
    roofs: Vec<Roof>,
    dormers: Vec<Dormer>,
    built: Vec<Built>,
}

/// The roofs of `level` in straight planes, open under those of `built` that are over the box round `near`.
fn opened(model: &ArchModel, level: u32, built: &[Built], near: &[Vec2]) -> Vec<Roof> {
    let mut roofs: Vec<Roof> = model.roofs.iter().filter(|r| r.level == level).cloned().collect();
    let (lo, hi) = bounds(near);
    let over = |b: &&Built| {
        let (from, to) = bounds(&b.hole);
        from.x <= hi.x && to.x >= lo.x && from.y <= hi.y && to.y >= lo.y
    };
    for b in built.iter().filter(over) {
        let Some(r) = roofs.iter_mut().find(|r| r.id == b.roof) else { continue };
        if let Some(p) = r.planes.get_mut(b.plane) {
            p.ring = with_hole(&p.ring, &b.inside);
        }
        r.planes.extend(b.ceiling_planes());
    }
    for r in &mut roofs {
        r.planes = r.planes.iter().flat_map(strips).collect();
    }
    roofs
}

fn bounds(points: &[Vec2]) -> (Vec2, Vec2) {
    let none = (Vec2::new(f64::INFINITY, f64::INFINITY), Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY));
    points.iter().fold(none, |(lo, hi), p| (Vec2::new(lo.x.min(p.x), lo.y.min(p.y)), Vec2::new(hi.x.max(p.x), hi.y.max(p.y))))
}

/// `ring` with the hole `inner` in it, as one ring: by even and odd crossings, as the ceilings read
/// theirs, the path out to the hole and back cancels.
fn with_hole(ring: &[Vec2], inner: &[Vec2]) -> Vec<Vec2> {
    let (Some(a), Some(b)) = (ring.first(), inner.first()) else { return ring.to_vec() };
    ring.iter().chain([a]).chain(inner).chain([b]).copied().collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ceiling::underside_z_of;
    use cadcraft_doc::arch::RoofProfile;

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    fn area(rings: &[Vec<Vec2>]) -> f64 {
        rings.iter().map(|r| crate::poly::ring_area(r)).sum()
    }

    #[test]
    fn a_line_through_a_comb_leaves_its_teeth_apart() {
        // Two teeth above y = 1, 1 and 2 wide.
        let comb = [v(0.0, 0.0), v(6.0, 0.0), v(6.0, 3.0), v(4.0, 3.0), v(4.0, 1.0), v(1.0, 1.0), v(1.0, 3.0), v(0.0, 3.0)];
        let above = part_where(&comb, |p| p.y - 2.0);
        assert_eq!(above.len(), 2, "{above:?}");
        assert!((area(&above) - 3.0).abs() < 1e-9);
        let below = part_where(&comb, |p| 2.0 - p.y);
        assert_eq!(below.len(), 1);
        assert!((area(&below) - 9.0).abs() < 1e-9);
        // Along the bottom of the gap: the teeth touch the line and nothing is lost.
        assert!((area(&part_where(&comb, |p| p.y - 1.0)) - 6.0).abs() < 1e-9);
        assert_eq!(part_where(&comb, |p| p.y - 9.0), Vec::<Vec<Vec2>>::new());
        assert_eq!(part_where(&comb, |p| p.y + 9.0), vec![comb.to_vec()]);
    }

    #[test]
    fn strips_cover_the_plane_at_the_same_height() {
        let plane = RoofPlane {
            ring: vec![v(0.0, 0.0), v(10.0, 0.0), v(6.0, 4.0), v(4.0, 4.0)],
            slope: 2.0,
            base_edge: [0.0, 0.0, 10.0, 0.0],
            overhang: 0.5,
            eave_z: 2.4,
            profile: Some(RoofProfile { points: vec![[-0.5, -1.0], [1.0, 2.0], [3.5, 3.0]], smooth: false }),
            ..RoofPlane::default()
        };
        let parts = strips(&plane);
        assert_eq!(parts.len(), 2);
        assert!((parts.iter().map(|p| p.projected_area).sum::<f64>() - 24.0).abs() < 1e-9);
        // The knee lies 1.0 from the eave line, which lies 0.5 in from the outline.
        assert!((underside_z_of(&plane, v(5.0, 1.5)).unwrap() - 4.4).abs() < 1e-9);
        for p in [v(5.0, 0.2), v(5.0, 1.0), v(5.0, 2.0), v(5.0, 3.9)] {
            let on = parts.iter().find(|s| cadcraft_geom::point_in_polygon(&s.ring, p)).unwrap();
            assert!((underside_z_of(on, p).unwrap() - underside_z_of(&plane, p).unwrap()).abs() < 1e-9, "{p:?}");
        }
    }
}
