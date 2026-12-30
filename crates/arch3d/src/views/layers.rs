//! The layers of the walls a section cuts: the cut of such a wall is a strip for each layer it goes through.

use std::collections::BTreeSet;

use cadcraft_arch::join::share_level;
use cadcraft_arch::wall_layers::{fill_of, passes, wall_layers};
use cadcraft_doc::arch::{ArchKind, ViewRing, WallPart};
use cadcraft_doc::{ArchId, ArchModel};
use cadcraft_geom::Vec2;

use crate::hlr::OrthoView;
use crate::section::Plane;

/// Strips narrower than this are nothing (m).
const LEAST: f64 = 1e-7;
/// What is left of a wall beside its strips is looked at only when it is wider than this (m).
const REST: f64 = 1e-4;

/// A layer where the plane goes through it: from where to where across the sheet, and from where to where up it.
struct Strip {
    wall: ArchId,
    /// The place in the plan.
    at: Vec2,
    layer: u32,
    material: String,
    fill: String,
    u: (f64, f64),
    v: (f64, f64),
}

/// The walls that have layers.
pub(super) fn layered_walls(model: &ArchModel) -> BTreeSet<ArchId> {
    if !model.has_ruling_types() {
        return BTreeSet::new();
    }
    model.walls.iter().filter(|w| !model.layered_parts(w).is_empty()).map(|w| w.id).collect()
}

/// `rings` with each cut through a wall that has layers in its strips; the others are as they were.
pub(super) fn split_rings(model: &ArchModel, view: &OrthoView, plane: &Plane, rings: Vec<ViewRing>) -> Vec<ViewRing> {
    if !model.has_ruling_types() || !rings.iter().any(|r| is_wall(r)) {
        return rings;
    }
    let strips = strips(model, view, plane);
    if strips.is_empty() {
        return rings;
    }
    let mut out = Vec::with_capacity(rings.len());
    for ring in rings {
        let own = strips.iter().any(|s| s.wall == ring.object);
        let Some(w) = model.wall(ring.object).filter(|_| own && is_wall(&ring)) else {
            out.push(ring);
            continue;
        };
        let (lo, hi) = reach(&ring.points, 0);
        for s in &strips {
            // The studs of another wall go on into this one where it ends on it.
            let near = s.wall == ring.object || model.wall(s.wall).is_some_and(|o| share_level(model, w, o));
            if !near || s.u.0 > hi - LEAST || s.u.1 < lo + LEAST {
                continue;
            }
            // The outer lines are the wall's own, whatever the solid was rounded to.
            let mut v = s.v;
            if let Some(other) = model.wall(s.wall).filter(|_| s.wall != ring.object) {
                // A lower one goes in no higher than it is.
                let Some((a, b)) = passes(model, w, other, s.at) else { continue };
                v = (v.0.max(a), v.1.min(b));
            }
            let u = (if s.u.0 < lo + REST { f64::NEG_INFINITY } else { s.u.0 }, if s.u.1 > hi - REST { f64::INFINITY } else { s.u.1 });
            for mut points in clip(&ring.points, u, v) {
                snap(&mut points, (lo, hi), s.u);
                let (layer, fill) = (Some(s.layer), s.fill.clone());
                out.push(ViewRing { object: s.wall, material: s.material.clone(), points, layer, fill, ..ring.clone() });
            }
        }
        // A part no type rules, over or under the one with layers, is as it was.
        for part in model.wall(ring.object).map(|w| unruled(model, w)).into_iter().flatten() {
            out.extend(clip(&ring.points, (f64::NEG_INFINITY, f64::INFINITY), part).into_iter().map(|points| ViewRing { points, ..ring.clone() }));
        }
    }
    out
}

/// A cut through a wall's own body: not its boards, not its glass.
fn is_wall(r: &ViewRing) -> bool {
    let m = r.material.to_ascii_lowercase();
    r.kind == ArchKind::Wall && m != crate::wall_glass::MATERIAL && !m.starts_with("wall-trim") && !m.starts_with("wall-cast")
}

/// The heights over the ground of the part of the split wall `w` that has no layers, when it has one.
fn unruled(model: &ArchModel, w: &cadcraft_doc::Wall) -> Option<(f64, f64)> {
    let split = w.split.as_ref()?;
    let base = w.bottom_z(&model.levels) + split.height;
    match model.layered_parts(w).as_slice() {
        [one] if one.part == WallPart::Below => Some((base, f64::INFINITY)),
        [one] if one.part == WallPart::Above => Some((f64::NEG_INFINITY, base)),
        _ => None,
    }
}

/// Every layer the plane goes through.
fn strips(model: &ArchModel, view: &OrthoView, plane: &Plane) -> Vec<Strip> {
    let mut out = Vec::new();
    let across = |p: Vec2| view.project([p.x, p.y, 0.0])[0];
    let off = |p: Vec2| plane.distance([p.x, p.y, 0.0]);
    for l in wall_layers(model, false) {
        let Some(w) = model.wall(l.wall) else { continue };
        let split = w.bottom_z(&model.levels) + w.split.as_ref().map_or(0.0, |s| s.height);
        let v = match l.part {
            WallPart::Whole => (f64::NEG_INFINITY, f64::INFINITY),
            WallPart::Below => (f64::NEG_INFINITY, split),
            WallPart::Above => (split, f64::INFINITY),
        };
        for (i, layer) in l.ty.layers.iter().enumerate() {
            let mut add = |ring: &[Vec2], v: (f64, f64)| {
                // Compared, not subtracted: "as far as the wall goes" is infinite, and infinity less infinity is no number.
                if v.1 <= v.0 + LEAST {
                    return;
                }
                let mut at: Vec<(f64, Vec2)> = Vec::new();
                for (k, a) in ring.iter().enumerate() {
                    let Some(b) = ring.get((k + 1) % ring.len()) else { continue };
                    let (p, q) = (off(*a), off(*b));
                    if (p >= 0.0) != (q >= 0.0) {
                        let c = a.lerp(*b, p / (p - q));
                        at.push((across(c), c));
                    }
                }
                at.sort_by(|a, b| a.0.total_cmp(&b.0));
                for u in at.chunks_exact(2) {
                    if let [(a, p), (b, q)] = u
                        && b - a > LEAST
                    {
                        out.push(Strip {
                            wall: l.wall,
                            at: p.mid(*q),
                            layer: u32::try_from(i + 1).unwrap_or(u32::MAX),
                            material: layer.material.clone(),
                            fill: fill_of(l.ty, i).to_string(),
                            u: (*a, *b),
                            v,
                        });
                    }
                }
            };
            for ring in l.rings(i) {
                add(&ring, v);
            }
            // Over a lower wall that ends on this one, and under one that starts higher up, the layer goes on.
            for n in l.notches.get(i).into_iter().flatten() {
                let ring = l.ring(i, &n.piece);
                let Some(at) = ring.first() else { continue };
                if let Some((from, to)) = model.wall(n.by).and_then(|o| passes(model, w, o, *at)) {
                    add(&ring, (v.0, v.1.min(from)));
                    add(&ring, (v.0.max(to), v.1));
                }
            }
        }
    }
    out
}

fn reach(points: &[[f64; 2]], axis: usize) -> (f64, f64) {
    points.iter().filter_map(|p| p.get(axis)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)))
}

/// Put the outer edges of a strip where the layer says they are: the solid's corners are rounded to single precision.
fn snap(points: &mut [[f64; 2]], (lo, hi): (f64, f64), (a, b): (f64, f64)) {
    for p in points {
        if (p[0] - lo).abs() < 1e-6 && (a - lo).abs() < 1e-6 {
            p[0] = a;
        } else if (p[0] - hi).abs() < 1e-6 && (b - hi).abs() < 1e-6 {
            p[0] = b;
        }
    }
}

/// What of the ring `points` lies in the box `u` by `v`: nothing, or one ring.
fn clip(points: &[[f64; 2]], u: (f64, f64), v: (f64, f64)) -> Vec<Vec<[f64; 2]>> {
    let mut out = points.to_vec();
    for (axis, limit, keep) in [(0, u.0, 1.0), (0, u.1, -1.0), (1, v.0, 1.0), (1, v.1, -1.0)] {
        if limit.is_finite() {
            out = half(&out, axis, limit, keep);
        }
    }
    out.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12);
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    let (a, b) = (reach(&out, 0), reach(&out, 1));
    if out.len() < 3 || a.1 - a.0 < LEAST || b.1 - b.0 < LEAST { Vec::new() } else { vec![out] }
}

/// The part of `points` on one side of the line where the coordinate `axis` is `limit`.
fn half(points: &[[f64; 2]], axis: usize, limit: f64, keep: f64) -> Vec<[f64; 2]> {
    let off = |p: &[f64; 2]| (p.get(axis).copied().unwrap_or(0.0) - limit) * keep;
    let mut out = Vec::with_capacity(points.len() + 2);
    for (i, a) in points.iter().enumerate() {
        let Some(b) = points.get((i + 1) % points.len()) else { continue };
        let (p, q) = (off(a), off(b));
        if p >= 0.0 {
            out.push(*a);
        }
        if (p > 0.0 && q < 0.0) || (p < 0.0 && q > 0.0) {
            let t = p / (p - q);
            let mut c = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if let Some(x) = c.get_mut(axis) {
                *x = limit;
            }
            out.push(c);
        }
    }
    out
}
