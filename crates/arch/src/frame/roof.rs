//! The frame of a roof: rafters, the ridges, hips and valleys they meet in, and headers with trimmers round what
//! stands in a slope.

use cadcraft_doc::arch::{ArchId, LumberSize, PlanePart, Roof, RoofEdgeKind, RoofPlane};
use cadcraft_geom::Vec2;

use super::member::{Framed, Laid, Member, MemberRole, Place};
use super::{MOST, Timber};
use crate::boards::{Board, Patch};
use crate::panelling::strips;

/// Everything the frame of one roof is laid out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RoofIn {
    pub roof: Roof,
    /// What the dormers and skylights cut out of it, each with the plane it is in.
    pub holes: Vec<(usize, Vec<Vec2>)>,
}

/// Whether `p` is a slope one frames.
pub(super) fn is_framed(p: &RoofPlane) -> bool {
    !matches!(p.part, PlanePart::Parapet | PlanePart::Cap) && p.ring.len() >= 3
}

/// The rafters in the planes of a roof, with the ridges, hips and valleys they meet in, and beside each member the
/// planes it is in or along.
pub(super) fn lay(id: ArchId, i: &RoofIn, timber: &Timber) -> (Vec<Member>, Vec<Vec<usize>>) {
    let w = timber.layout.rafter.width;
    let mut out = Laid::new(Framed::Roof, id);
    let mut on: Vec<Vec<usize>> = Vec::new();
    let mut planes: Vec<(usize, RoofPlane)> = Vec::new();
    for (k, p) in i.roof.planes.iter().enumerate().filter(|(_, p)| is_framed(p)) {
        let holes: Vec<&[Vec2]> = i.holes.iter().filter(|(plane, _)| *plane == k).map(|(_, hole)| hole.as_slice()).collect();
        for p in crate::roof_parts::strips(p) {
            rafters(&mut out, &p, timber, &holes);
            planes.push((k, p));
        }
        on.resize(out.len(), vec![k]);
    }
    for e in &i.roof.edges {
        let role = match e.kind {
            RoofEdgeKind::Ridge => MemberRole::Ridge,
            RoofEdgeKind::Hip => MemberRole::Hip,
            RoofEdgeKind::Valley => MemberRole::Valley,
            RoofEdgeKind::Knee => MemberRole::Purlin,
            _ => continue,
        };
        let mid = e.a.lerp(e.b, 0.5);
        let along =
            |p: &RoofPlane| p.ring.iter().zip(p.ring.iter().cycle().skip(1)).any(|(a, b)| crate::poly::point_segment_dist(mid, *a, *b) < 1e-3);
        let beside: Vec<&(usize, RoofPlane)> = planes.iter().filter(|(_, p)| along(p)).collect();
        let Some((_, plane)) = beside.first() else { continue };
        let (dir, len, rise) = ((e.b - e.a).normalized(), e.a.dist(e.b), e.zb - e.za);
        if !(len > 4.0 * w) || !rise.is_finite() {
            continue;
        }
        // It stops short of the piece it runs into, and stays under the covering beside it.
        let (a, b) = (e.a + dir * w, e.b - dir * w);
        let n = dir.perp() * (w / 2.0);
        let deep = depth_of(plane, &timber.layout.rafter) * 1.15;
        let slope = rise / len;
        let foot = e.za + depth_of(plane, &timber.layout.rafter) - deep - plane.slope.abs() * w / 2.0;
        let at = |z: f64| [dir.x * slope, dir.y * slope, z - slope * e.a.dot(dir)];
        let board = Board {
            ring: vec![a - n, b - n, b + n, a + n],
            z: (foot, foot + deep),
            along: dir,
            tilt: Some([at(foot), at(foot + deep)]),
            material: timber.material.clone(),
            ..Default::default()
        };
        out.add(role, Place::At(mid), LumberSize::new(w, deep / slope.hypot(1.0)), board);
        on.push(beside.iter().map(|(k, _)| *k).collect());
    }
    (out.done(), on)
}

/// The depth of a rafter in `p`, no more than the roof is thick.
fn fitted(p: &RoofPlane, rafter: &LumberSize) -> f64 {
    rafter.depth.min(p.thickness)
}

/// The upright depth of a rafter in `p`.
fn depth_of(p: &RoofPlane, rafter: &LumberSize) -> f64 {
    fitted(p, rafter) * p.slope.hypot(1.0)
}

/// The rafters of `p`, with the headers and the trimmers that carry them round the `holes` in it.
fn rafters(out: &mut Laid, p: &RoofPlane, timber: &Timber, holes: &[&[Vec2]]) {
    let [x0, y0, x1, y1] = p.base_edge;
    let eave = (Vec2::new(x1, y1) - Vec2::new(x0, y0)).normalized();
    let up = eave.perp();
    let (Some(at), Some(uphill)) = (crate::ceiling::underside_z_of(p, Vec2::ZERO), crate::ceiling::underside_z_of(p, up)) else { return };
    let rafter = &timber.layout.rafter;
    let deep = depth_of(p, rafter);
    if !(deep > 0.02) || p.ring.len() < 3 {
        return;
    }
    let slope = uphill - at;
    let plane = |z: f64| [up.x * slope, up.y * slope, z];
    let size = LumberSize::new(rafter.width, fitted(p, rafter));
    let mut push = |role: MemberRole, ring: Vec<Vec2>, along: Vec2| {
        let foot = ring.iter().map(|q| at + slope * q.dot(up)).fold(f64::INFINITY, f64::min);
        let place = Place::At(crate::poly::centre(&ring));
        let board = Board {
            ring,
            z: (foot, foot + deep),
            along,
            tilt: Some([plane(at), plane(at + deep)]),
            material: timber.material.clone(),
            ..Default::default()
        };
        out.add(role, place, size.clone(), board);
    };
    let (w, extent) = (rafter.width, crate::panelling::extent);
    let on_plane = |s: f64| strips(std::slice::from_ref(&p.ring), up, eave * s, w, w / 2.0);
    let (lo, hi) = extent(&p.ring, eave);
    // Every hole along the eave and up the slope. Holes that share a trimmer are framed as one.
    let mut wells: Vec<Patch> = Vec::new();
    for hole in holes {
        let ((u0, u1), (z0, z1)) = (extent(hole, eave), extent(hole, up));
        let mut well = Patch::new(u0, u1, z0, z1);
        wells.retain(|o| {
            let apart = o.u1 + 2.0 * w <= well.u0 || o.u0 >= well.u1 + 2.0 * w || o.z1 + 2.0 * w <= well.z0 || o.z0 >= well.z1 + 2.0 * w;
            if !apart {
                well = Patch::new(well.u0.min(o.u0), well.u1.max(o.u1), well.z0.min(o.z0), well.z1.max(o.z1));
            }
            apart
        });
        wells.push(well);
    }
    // `ring`, a piece along the slope from `s` to `t`, without what lies in a well or its headers.
    let clear = |ring: Vec<Vec2>, (s, t): (f64, f64)| {
        let mut parts = vec![ring];
        for h in wells.iter().filter(|h| s < h.u1 - 1e-6 && t > h.u0 + 1e-6) {
            let cut = |r: &Vec<Vec2>| [(f64::NEG_INFINITY, h.z0 - w), (h.z1 + w, f64::INFINITY)].map(|(a, b)| crate::panelling::between(r, up, a, b));
            parts = parts.iter().flat_map(cut).filter(|r| r.len() >= 3).collect();
        }
        parts
    };
    let mut beside: Vec<(f64, f64)> = Vec::new();
    for h in &wells {
        for s in [h.u0 - w, h.u1] {
            beside.push((s, s + w));
            for ring in on_plane(s + w / 2.0).into_iter().flat_map(|r| clear(r, (s, s + w))) {
                push(MemberRole::Trimmer, ring, up);
            }
        }
        for z in [h.z0 - w, h.z1] {
            let ring = [(h.u0, z), (h.u1, z), (h.u1, z + w), (h.u0, z + w)].map(|(u, v)| eave * u + up * v).to_vec();
            if ring.iter().all(|q| cadcraft_geom::point_in_polygon(&p.ring, *q)) {
                push(MemberRole::Header, ring, eave);
            }
        }
    }
    let bays = (((hi - lo - w) / timber.layout.rafter_spacing).round().max(1.0) as usize).min(MOST);
    let gap = (hi - lo - w - 2e-3) / bays as f64;
    for k in 0..=bays {
        let s = lo + 1e-3 + gap * k as f64;
        // A trimmer stands in for a rafter in the same place.
        if beside.iter().any(|(a, b)| s < b - 1e-6 && s + w > a + 1e-6) {
            continue;
        }
        for ring in on_plane(s + w / 2.0).into_iter().flat_map(|r| clear(r, (s, s + w))) {
            push(MemberRole::Rafter, ring, up);
        }
    }
}
