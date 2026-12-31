//! Which arch objects lie under a point in plan.
//!
//! The UI's plan pick uses only the smallest object. Commands that must offer every object under a
//! click use [`all_at`]; the smallest-only behaviour stays in [`objects_at`].

use cadcraft_doc::{ArchModel, Handle, arch as ids};
use cadcraft_geom::Vec2;

/// Distance from `p` to the closed ring `ring` (zero inside it) and the ring's area.
fn ring_distance(ring: &[Vec2], p: Vec2) -> Option<(f64, f64)> {
    if ring.len() < 3 || ring.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let (mut inside, mut area, mut best) = (false, 0.0, f64::INFINITY);
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        area += a.x * b.y - b.x * a.y;
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        let ab = b - *a;
        let t = if ab.dot(ab) > 0.0 { ((p - *a).dot(ab) / ab.dot(ab)).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min(p.dist(*a + ab * t));
    }
    Some((if inside { 0.0 } else { best }, (area / 2.0).abs()))
}

fn handle_key(h: Handle) -> String {
    format!("{h:?}")
}

struct Offered {
    area: f64,
    handle: Handle,
}

fn offer(out: &mut Vec<Offered>, ring: &[Vec2], p: Vec2, aperture: f64, handle: Handle) {
    if let Some((distance, area)) = ring_distance(ring, p)
        && distance <= aperture
    {
        out.push(Offered { area, handle });
    }
}

fn shown(model: &ArchModel, level: u32) -> bool {
    model.plan_level.is_none_or(|l| l == level)
}

fn sorted(out: &mut Vec<Offered>) {
    out.sort_by(|a, b| a.area.total_cmp(&b.area).then_with(|| handle_key(a.handle).cmp(&handle_key(b.handle))));
    let mut kept: Vec<Offered> = Vec::with_capacity(out.len());
    for offer in out.drain(..) {
        if !kept.iter().any(|old| old.handle == offer.handle) {
            kept.push(offer);
        }
    }
    *out = kept;
}

/// Every arch object whose plan outline holds `p` or lies within `aperture`, smallest first.
///
/// These are the objects the interactive plan pick has always considered. Equal outlines are
/// ordered by handle so a click is deterministic, and each handle is offered once.
pub fn objects_at(model: &ArchModel, p: Vec2, aperture: f64) -> Vec<Handle> {
    let mut out = Vec::new();
    let on_level = |w: &cadcraft_doc::Wall| model.plan_level.is_none_or(|l| crate::room::wall_on_level(model, w, l));

    for w in model.walls.iter().filter(|w| on_level(w)) {
        if let Some(ring) = crate::wall::wall_polygon(w) {
            offer(&mut out, &ring, p, aperture, ids::arch_handle(w.id));
        }
    }
    for o in &model.openings {
        let Some(w) = model.wall(o.host).filter(|w| on_level(w)) else { continue };
        let Some(dir) = crate::wall::wall_dir(w) else { continue };
        let (hw, ht) = (o.width.max(o.rough_width) / 2.0, w.thickness / 2.0);
        let c = w.start + dir * o.offset;
        let n = dir.perp();
        offer(
            &mut out,
            &[c - dir * hw - n * ht, c + dir * hw - n * ht, c + dir * hw + n * ht, c - dir * hw + n * ht],
            p,
            aperture,
            ids::opening_handle(o.id),
        );
    }

    let items = model
        .cabinets
        .iter()
        .filter(|c| shown(model, c.level))
        .map(|c| ids::cabinet_handle(c.id))
        .chain(model.fixtures.iter().filter(|f| shown(model, f.level)).map(|f| ids::fixture_handle(f.id)))
        .chain(model.furnishings.iter().filter(|f| shown(model, f.level)).map(|f| ids::furnishing_handle(f.id)));
    for h in items {
        if let Some(ring) = crate::dimension::object_outline(model, h) {
            offer(&mut out, &ring, p, aperture, h);
        }
    }
    for bs in model.backsplashes.iter().filter(|b| shown(model, b.level)) {
        for band in crate::backsplash::plan_bands(model, bs) {
            offer(&mut out, &band, p, aperture, ids::backsplash_handle(bs.id));
        }
    }
    for s in model.stairs.iter().filter(|s| shown(model, s.from_level) || shown(model, s.to_level)) {
        if let Some(parts) = crate::stair_layout::stair_parts(model, s) {
            offer(&mut out, &parts.outline(), p, aperture, ids::stair_handle(s.id));
        }
    }
    for l in model.lights.iter().filter(|l| shown(model, l.level)) {
        let pts: Vec<Vec2> = crate::light_symbol::plan_symbol(l).into_iter().flatten().collect();
        let Some(first) = pts.first().copied() else { continue };
        let lo = pts.iter().fold(first, |a, v| Vec2::new(a.x.min(v.x), a.y.min(v.y)));
        let hi = pts.iter().fold(first, |a, v| Vec2::new(a.x.max(v.x), a.y.max(v.y)));
        offer(&mut out, &[lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)], p, aperture, ids::light_handle(l.id));
    }

    sorted(&mut out);
    out.into_iter().map(|o| o.handle).collect()
}

/// Every [`objects_at`] candidate, plus the rooms and roofs of the shown level, smallest first.
pub fn all_at(model: &ArchModel, p: Vec2, aperture: f64) -> Vec<Handle> {
    let mut out: Vec<Offered> = Vec::new();
    let base = objects_at(model, p, aperture).into_iter().map(|handle| {
        let area = ring_distance_for_handle(model, handle, p).unwrap_or((0.0, 0.0)).1;
        Offered { area, handle }
    });
    out.extend(base);

    for room in model.rooms.iter().filter(|r| shown(model, r.level)) {
        offer(&mut out, &room.polygon, p, aperture, cadcraft_doc::room_handle(room.id));
    }
    for roof in model.roofs.iter().filter(|r| shown(model, r.level)) {
        for plane in &roof.planes {
            offer(&mut out, &plane.ring, p, aperture, ids::arch_handle(roof.id));
        }
    }

    sorted(&mut out);
    out.into_iter().map(|o| o.handle).collect()
}

fn ring_distance_for_handle(model: &ArchModel, handle: Handle, p: Vec2) -> Option<(f64, f64)> {
    for w in &model.walls {
        if ids::arch_handle(w.id) == handle {
            return crate::wall::wall_polygon(w).and_then(|ring| ring_distance(&ring, p));
        }
    }
    for o in &model.openings {
        if ids::opening_handle(o.id) == handle {
            let w = model.wall(o.host)?;
            let dir = crate::wall::wall_dir(w)?;
            let (hw, ht) = (o.width.max(o.rough_width) / 2.0, w.thickness / 2.0);
            let c = w.start + dir * o.offset;
            let n = dir.perp();
            return ring_distance(&[c - dir * hw - n * ht, c + dir * hw - n * ht, c + dir * hw + n * ht, c - dir * hw + n * ht], p);
        }
    }
    for room in &model.rooms {
        if cadcraft_doc::room_handle(room.id) == handle {
            return ring_distance(&room.polygon, p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use cadcraft_doc::arch::{ArchId, ArchModel, Room, Wall};

    #[test]
    fn all_at_adds_rooms_after_objects_at() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::ZERO, Vec2::new(10.0, 0.0), 0.2));
        model.rooms.push(Room { id: ArchId(0), polygon: vec![Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 5.0)], ..Room::default() });

        let p = Vec2::new(5.0, 0.0);
        let only = objects_at(&model, p, 0.0);
        let all = all_at(&model, p, 0.0);
        assert_eq!(only.len(), 1);
        assert_eq!(all.len(), 2);
        // Smallest first: the room's outline is the larger of the two, so it is added behind.
        assert_eq!(all.first().copied(), only.first().copied(), "objects_at keeps its place");
        assert_eq!(all.last().copied(), Some(cadcraft_doc::room_handle(ArchId(0))), "the room is added behind them");
    }
}
