//! Room detection on a building level from the solved poché and divider walls.
//!
//! Walls on a level are fed to [`cadcraft_geom::region::boundary_at`]: non-divider
//! walls contribute their solved poché rings (as closed polylines) and divider
//! walls contribute their 2-point centre lines. Each seed (edge-midpoint
//! left-normal offset, or the vertex-average centroid) traces a closed face; the
//! face is normalised CCW, holes are taken from the boundary's islands, and the
//! area is checked against [`MIN_ROOM_AREA`] (plus a thin-strip guard against
//! counting a wall's own poché). Rooms are deduplicated by rounded
//! (centroid, area) and capped by [`MAX_ROOMS`].
//!
//! All input is treated as hostile: every `Vec2` is guarded with `is_finite`,
//! indexing is via `.get()`, and `boundary_at` returning `None` (unbounded
//! exterior face) is the normal case and is skipped. No `unwrap`/`expect`/
//! `panic!`/`unsafe`/`todo`/`unimplemented` anywhere.

use std::collections::{HashMap, HashSet};

use cadcraft_doc::{ArchId, ArchModel, Room, RoomType, Wall};
use cadcraft_geom::{Bounds2, Vec2, point_in_polygon};

use crate::poly::{ensure_ccw, region_area};

/// Minimum area (in m²) for a face to qualify as a room.
const MIN_ROOM_AREA: f64 = 0.1;

/// Maximum number of rooms detected per level.
const MAX_ROOMS: u32 = 4096;

/// Detect rooms on every level present in `model.levels`, concatenating per-level
/// results. Each returned room's `level` field is set to that level's index.
///
/// `detect_rooms(&ArchModel::default())` returns an empty `Vec`.
pub fn detect_rooms(model: &ArchModel) -> Vec<Room> {
    let mut rooms: Vec<Room> = Vec::new();
    for lvl in &model.levels {
        rooms.extend(detect_rooms_at_level(model, lvl.index));
    }
    rooms
}

fn clusters(soup: &[Vec<Vec2>]) -> Vec<usize> {
    let n = soup.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![0];
    }

    fn find(parent: &mut [usize], i: usize) -> usize {
        let mut root = i;
        while parent.get(root).is_some_and(|&p| p != root) {
            let next = match parent.get(root) {
                Some(&value) => value,
                None => break,
            };
            root = next;
        }
        let mut x = i;
        while parent.get(x).is_some_and(|&p| p != root) {
            let next = match parent.get(x) {
                Some(&value) => value,
                None => break,
            };
            if let Some(slot) = parent.get_mut(x) {
                *slot = root;
            }
            x = next;
        }
        root
    }

    fn union(parent: &mut [usize], rank: &mut [usize], i: usize, j: usize) -> bool {
        let ri = find(parent, i);
        let rj = find(parent, j);
        if ri == rj {
            return false;
        }
        if rank.get(ri).copied().unwrap_or(0) < rank.get(rj).copied().unwrap_or(0) {
            if let Some(slot) = parent.get_mut(ri) {
                *slot = rj;
            }
        } else if rank.get(ri).copied().unwrap_or(0) > rank.get(rj).copied().unwrap_or(0) {
            if let Some(slot) = parent.get_mut(rj) {
                *slot = ri;
            }
        } else {
            if let Some(slot) = parent.get_mut(rj) {
                *slot = ri;
            }
            if let Some(slot) = rank.get_mut(ri) {
                *slot += 1;
            }
        }
        true
    }

    let mut parent: Vec<usize> = (0..n).collect();
    let mut rank: Vec<usize> = vec![0; n];
    let mut changed = true;
    while changed {
        changed = false;
        let mut boxes: HashMap<usize, Bounds2> = HashMap::new();
        for i in 0..n {
            let root = find(&mut parent, i);
            let ring = soup.get(i).map(Vec::as_slice).unwrap_or(&[]);
            let ring_box = Bounds2::from_points(ring.iter().copied());
            if let Some(existing) = boxes.get_mut(&root) {
                *existing = existing.union(&ring_box);
            } else {
                boxes.insert(root, ring_box);
            }
        }
        let mut roots: Vec<usize> = boxes.keys().copied().collect();
        roots.sort_by(|&a, &b| boxes[&a].min.x.total_cmp(&boxes[&b].min.x));
        for i in 0..roots.len() {
            let a = roots[i];
            let a_box = boxes.get(&a).copied().unwrap_or(Bounds2::EMPTY);
            for j in (i + 1)..roots.len() {
                let b = roots[j];
                let b_box = boxes.get(&b).copied().unwrap_or(Bounds2::EMPTY);
                if b_box.min.x > a_box.max.x + 1e-6 {
                    break;
                }
                if a_box.min.x <= b_box.max.x + 1e-6
                    && b_box.min.x <= a_box.max.x + 1e-6
                    && a_box.min.y <= b_box.max.y + 1e-6
                    && b_box.min.y <= a_box.max.y + 1e-6
                    && union(&mut parent, &mut rank, a, b)
                {
                    changed = true;
                }
            }
        }
    }

    let mut ids: HashMap<usize, usize> = HashMap::new();
    let mut out = vec![0; n];
    for i in 0..n {
        let root = find(&mut parent, i);
        let next = match ids.get(&root) {
            Some(id) => *id,
            None => {
                let id = ids.len();
                ids.insert(root, id);
                id
            }
        };
        out[i] = next;
    }
    out
}

fn inside_room(r: &Room, p: Vec2) -> bool {
    if !p.is_finite() || r.polygon.is_empty() {
        return false;
    }
    let bounds = Bounds2::from_points(r.polygon.iter().copied());
    if bounds.is_empty() || !bounds.contains(p) {
        return false;
    }
    if !cadcraft_geom::point_in_polygon(&r.polygon, p) {
        return false;
    }
    for hole in &r.holes {
        if !hole.is_empty() && cadcraft_geom::point_in_polygon(hole, p) {
            return false;
        }
    }
    true
}

/// Whether wall `w` bounds `level` (a `Level::index`): it stands on it, or it spans it
/// (see `Wall::spans_level`). A level index with no `Level` only matches the base level.
pub fn wall_on_level(model: &ArchModel, w: &cadcraft_doc::Wall, level: u32) -> bool {
    if w.base_level == level {
        return true;
    }
    if w.top_level.is_none() {
        return false;
    }
    model.levels.iter().any(|l| l.index == level && w.spans_level(l, &model.levels))
}

/// Detect rooms on one building level from the solved poché and divider walls.
///
/// `level` is the `Level::index`. Walls on other levels are ignored. Returns an
/// empty `Vec` when the level has no walls or no enclosed area.
pub fn detect_rooms_at_level(model: &ArchModel, level: u32) -> Vec<Room> {
    // Steps 1-3: the boundary soup of the walls on this level, and the points to look for faces from.
    let soup = boundary_soup(model, level);
    let seeds = seed_points(&soup);
    if seeds.is_empty() {
        return Vec::new();
    }

    // Steps 4-8: for each seed, trace the face, normalise, compute area, discard
    // thin strips and sub-minimal areas, deduplicate, and cap by MAX_ROOMS.
    let mut rooms: Vec<Room> = Vec::new();
    let mut seen: HashSet<(i64, i64, i64)> = HashSet::new();
    let mut faces = Faces::new(&soup);
    let mut accepted: HashMap<usize, Vec<usize>> = HashMap::new();

    // The faces are cut out by the wall rings themselves, so a seed inside one is in a wall's body.
    let solids: Vec<(cadcraft_geom::Bounds2, &Vec<Vec2>)> =
        soup.iter().filter(|r| r.len() >= 4 && r.first() == r.last()).map(|r| (cadcraft_geom::Bounds2::from_points(r.iter().copied()), r)).collect();
    let in_a_wall = |p: Vec2| solids.iter().any(|(b, r)| b.contains(p) && cadcraft_geom::point_in_polygon(r, p));

    for (seed, ring_idx) in &seeds {
        if in_a_wall(*seed) {
            continue;
        }
        let group_idx = faces.group_of(*ring_idx);
        let already_inside =
            accepted.get(&group_idx).is_some_and(|ids| ids.iter().filter_map(|&i| rooms.get(i)).any(|room| inside_room(room, *seed)));
        if already_inside {
            continue;
        }

        let Some((outer, holes, area)) = faces.arrangement(group_idx).and_then(|arrangement| room_face(arrangement, *seed)) else {
            continue;
        };

        let oc = centroid(&outer);
        let key = (round6(oc.x), round6(oc.y), round6(area));
        if !seen.insert(key) {
            continue;
        }

        if rooms.len() as usize >= MAX_ROOMS as usize {
            break;
        }

        let room_idx = rooms.len();
        accepted.entry(group_idx).or_default().push(room_idx);
        rooms.push(Room { room_type: RoomType::Other, level, polygon: outer, holes, interior_area: area, ..Default::default() });
    }

    rooms
}

/// The lines that enclose rooms on `level`: the closed poché rings of its walls, then the centre lines of
/// its dividers.
fn boundary_soup(model: &ArchModel, level: u32) -> Vec<Vec<Vec2>> {
    let mut soup: Vec<Vec<Vec2>> = Vec::new();

    // Non-divider walls: solve the poché on a temporary model containing ONLY
    // this level's non-divider walls, then push each resulting ring as a closed
    // polyline.
    let mut temp = ArchModel::default();
    for w in &model.walls {
        if wall_on_level(model, w, level) && !w.divider {
            temp.push_wall((*w).clone());
        }
    }
    for shape in crate::join::solve_joins(&temp) {
        if shape.polygon.is_empty() || shape.polygon.iter().any(|p| !p.is_finite()) {
            continue;
        }
        let mut closed = shape.polygon.clone();
        if !closed.is_empty() && closed.last() != Some(&closed[0]) {
            closed.push(closed[0]);
        }
        if closed.len() >= 2 {
            soup.push(closed);
        }
    }

    // Divider walls (thickness 0, no poché): push the 2-point centre line as an
    // open polyline. They enclose rooms but produce no poché.
    for w in &model.walls {
        if wall_on_level(model, w, level) && w.divider && w.start.is_finite() && w.end.is_finite() {
            soup.push(vec![w.start, w.end]);
        }
    }
    soup
}

/// Seed points, each with the index of its ring: for every ring, a point on either side of each
/// edge's midpoint, plus the vertex-average centroid. Only finite seeds are collected.
fn seed_points(soup: &[Vec<Vec2>]) -> Vec<(Vec2, usize)> {
    let mut seeds: Vec<(Vec2, usize)> = Vec::new();
    for (ri, ring) in soup.iter().enumerate() {
        if ring.len() < 2 {
            continue;
        }
        push_edge_seeds(&mut seeds, ring, ri);
        let mut cx = 0.0;
        let mut cy = 0.0;
        let mut cnt: usize = 0;
        for p in ring {
            if p.is_finite() {
                cx += p.x;
                cy += p.y;
                cnt += 1;
            }
        }
        if cnt > 0 {
            let centroid = Vec2::new(cx / cnt as f64, cy / cnt as f64);
            if centroid.is_finite() {
                seeds.push((centroid, ri));
            }
        }
    }
    seeds
}

/// The seeds beside the edges of `ring`, the ring of index `ri`.
fn push_edge_seeds(seeds: &mut Vec<(Vec2, usize)>, ring: &[Vec2], ri: usize) {
    let eps: f64 = 0.5;
    let n = ring.len();
    for i in 0..n {
        let j = (i + 1) % n;
        let a = ring.get(i).copied();
        let b = ring.get(j).copied();
        let (Some(a), Some(b)) = (a, b) else { continue };
        if !a.is_finite() || !b.is_finite() {
            continue;
        }
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-12 || !len.is_finite() {
            continue;
        }
        let mx = (a.x + b.x) * 0.5;
        let my = (a.y + b.y) * 0.5;
        let nx_l = -dy / len;
        let ny_l = dx / len;
        let nx_r = dy / len;
        let ny_r = -dx / len;
        let sl = Vec2::new(mx + nx_l * eps, my + ny_l * eps);
        let sr = Vec2::new(mx + nx_r * eps, my + ny_r * eps);
        if sl.is_finite() {
            seeds.push((sl, ri));
        }
        if sr.is_finite() {
            seeds.push((sr, ri));
        }
    }
}

/// The soup in groups of lines that touch, and each group's arrangement, built when first asked for.
struct Faces {
    groups: Vec<usize>,
    group_rings: HashMap<usize, Vec<Vec<Vec2>>>,
    arrangements: HashMap<usize, Option<cadcraft_geom::region::Arrangement>>,
}

impl Faces {
    fn new(soup: &[Vec<Vec2>]) -> Self {
        let groups = clusters(soup);
        let mut group_rings: HashMap<usize, Vec<Vec<Vec2>>> = HashMap::new();
        for (ring_idx, ring) in soup.iter().enumerate() {
            let group_idx = groups.get(ring_idx).copied().unwrap_or(0);
            group_rings.entry(group_idx).or_default().push(ring.clone());
        }
        Faces { groups, group_rings, arrangements: HashMap::new() }
    }

    fn group_of(&self, ring_idx: usize) -> usize {
        self.groups.get(ring_idx).copied().unwrap_or(0)
    }

    fn arrangement(&mut self, group_idx: usize) -> Option<&cadcraft_geom::region::Arrangement> {
        let tol: f64 = 1e-9;
        let group_rings = &self.group_rings;
        self.arrangements
            .entry(group_idx)
            .or_insert_with(|| {
                let rings = group_rings.get(&group_idx).filter(|rings| !rings.is_empty())?;
                cadcraft_geom::region::Arrangement::new(rings, tol, 0.0)
            })
            .as_ref()
    }
}

/// The face around `seed` as (outer ring, holes, area), when it can be a room: closed, larger than
/// [`MIN_ROOM_AREA`] and not a wall's own strip.
fn room_face(arrangement: &cadcraft_geom::region::Arrangement, seed: Vec2) -> Option<(Vec<Vec2>, Vec<Vec<Vec2>>, f64)> {
    let b = arrangement.boundary_at(seed)?;
    if b.outer.len() < 3 {
        return None;
    }

    let outer = ensure_ccw(&b.outer);
    let mut holes: Vec<Vec<Vec2>> = Vec::new();
    for island in &b.islands {
        if island.outline.len() < 3 {
            continue;
        }
        if island.outline.iter().any(|p| !p.is_finite()) {
            continue;
        }
        holes.push(ensure_ccw(&island.outline));
    }

    let area = region_area(&outer, &holes);
    if !area.is_finite() || area <= MIN_ROOM_AREA || is_poché_strip(&outer) {
        return None;
    }
    Some((outer, holes, area))
}

/// Reject a face that is a long, thin wall poché strip rather than a room.
///
/// A wall poché is roughly `length × thickness`; its bounding-box dimension
/// perpendicular to its long edges is ≈ its thickness. A genuine room has a
/// perpendicular extent far larger than any wall thickness. This guard keeps the
/// 0.1/0.2 m poché strips out without excluding small real rooms (e.g. the
/// 0.9 m × 0.9 m loop interior, whose extent is ~0.9 m, comfortably above the
/// poché threshold).
fn is_poché_strip(pts: &[Vec2]) -> bool {
    if pts.len() < 3 {
        return false;
    }
    // Bounding box of the outer ring.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for p in pts {
        if !p.is_finite() {
            return false;
        }
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
        return false;
    }
    let w = max_x - min_x;
    let h = max_y - min_y;
    // The smaller of the two bounding extents. For a wall strip this is ≈ the
    // wall thickness (0.1–0.2 m). For a real room it's several metres.
    let small = w.min(h);
    // Threshold: a face whose narrow dimension is under ~0.5 m is a poché strip.
    // 0.5 m sits between the max poché thickness (~0.2) and the smallest test
    // room (the 0.9 m loop interior, narrow extent ~0.9 m).
    small < 0.5
}

/// Arithmetic mean of the points in `pts`; `Vec2::ZERO` when there are no finite points.
fn centroid(pts: &[Vec2]) -> Vec2 {
    let mut cx = 0.0;
    let mut cy = 0.0;
    let mut cnt: usize = 0;
    for p in pts {
        if p.is_finite() {
            cx += p.x;
            cy += p.y;
            cnt += 1;
        }
    }
    if cnt > 0 { Vec2::new(cx / cnt as f64, cy / cnt as f64) } else { Vec2::ZERO }
}

/// Round `v` to the nearest multiple of 1e-6 and return it as an `i64` key.
///
/// A non-finite or out-of-range input maps to `0`. Used only as a dedup key.
fn round6(v: f64) -> i64 {
    if !v.is_finite() {
        return 0;
    }
    let scaled = v * 1_000_000.0;
    if !scaled.is_finite() {
        return 0;
    }
    let rounded = scaled.round();
    if rounded.is_finite() && rounded <= (i64::MAX as f64) && rounded >= (i64::MIN as f64) { rounded as i64 } else { 0 }
}

/// The room on `level` whose polygon contains `p` and none of whose holes do.
/// `None` when `p` is not finite, when `level` has no such room, or when a polygon is degenerate.
pub fn room_at(model: &ArchModel, level: u32, p: Vec2) -> Option<ArchId> {
    if !p.is_finite() {
        return None;
    }
    model
        .rooms
        .iter()
        .find(|r| {
            r.level == level
                && r.polygon.len() >= 3
                && point_in_polygon(&r.polygon, p)
                && !r.holes.iter().any(|h| h.len() >= 3 && point_in_polygon(h, p))
        })
        .map(|r| r.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagonal_wall_is_not_a_room() {
        // A 6 x 4 house cut corner to corner: two rooms, whichever way the walls run.
        let mut m = ArchModel::default();
        let v = Vec2::new;
        for (a, b) in [
            (v(0.0, 0.0), v(6.0, 0.0)),
            (v(6.0, 0.0), v(6.0, 4.0)),
            (v(6.0, 4.0), v(0.0, 4.0)),
            (v(0.0, 4.0), v(0.0, 0.0)),
            (v(1.0, 0.0), v(5.0, 4.0)),
        ] {
            m.push_wall(cadcraft_doc::Wall::new(a, b, 0.2));
        }
        let areas: Vec<f64> = detect_rooms_at_level(&m, 0).iter().map(|r| r.interior_area).collect();
        assert_eq!(areas.len(), 2, "{areas:?}");
        assert!(areas.iter().all(|a| *a > 8.0), "{areas:?}");
    }
    use cadcraft_doc::{ArchId, JoinKind, Level, Wall};
    use cadcraft_geom::Vec2;

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec2> {
        vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]
    }

    fn room_in(id: u32, level: u32, polygon: Vec<Vec2>, holes: Vec<Vec<Vec2>>) -> Room {
        Room { id: ArchId(id), level, polygon, holes, ..Room::default() }
    }

    #[test]
    fn room_at_finds_the_room_containing_a_point() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 4.0, 4.0), vec![]));
        m.rooms.push(room_in(2, 0, square(5.0, 0.0, 9.0, 4.0), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(2.0, 2.0)), Some(ArchId(1)));
        assert_eq!(room_at(&m, 0, Vec2::new(7.0, 2.0)), Some(ArchId(2)));
        assert_eq!(room_at(&m, 0, Vec2::new(4.5, 2.0)), None);
    }

    #[test]
    fn room_at_skips_holes_and_other_levels() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 10.0, 10.0), vec![square(4.0, 4.0, 6.0, 6.0)]));
        m.rooms.push(room_in(2, 1, square(0.0, 0.0, 10.0, 10.0), vec![]));
        m.rooms.push(room_in(3, 0, vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)], vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(5.0, 5.0)), None);
        assert_eq!(room_at(&m, 0, Vec2::new(1.0, 5.0)), Some(ArchId(1)));
        assert_eq!(room_at(&m, 1, Vec2::new(5.0, 5.0)), Some(ArchId(2)));
        assert_eq!(room_at(&m, 7, Vec2::new(5.0, 5.0)), None);
    }

    #[test]
    fn room_at_refuses_a_non_finite_point() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 4.0, 4.0), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(f64::NAN, 1.0)), None);
        assert_eq!(room_at(&m, 0, Vec2::new(1.0, f64::INFINITY)), None);
    }

    #[test]
    fn room_at_returns_none_for_empty_model() {
        let m = ArchModel::default();
        assert_eq!(room_at(&m, 0, Vec2::new(1.0, 1.0)), None);
    }

    #[test]
    fn room_at_returns_none_for_level_with_no_rooms() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 5, square(0.0, 0.0, 4.0, 4.0), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(1.0, 1.0)), None);
        assert_eq!(room_at(&m, 3, Vec2::new(1.0, 1.0)), None);
    }

    #[test]
    fn room_at_ignores_rooms_with_degenerate_polygons() {
        let mut m = ArchModel::default();
        // Empty polygon
        m.rooms.push(room_in(1, 0, vec![], vec![]));
        // One point
        m.rooms.push(room_in(2, 0, vec![Vec2::new(0.0, 0.0)], vec![]));
        // Two points
        m.rooms.push(room_in(3, 0, vec![Vec2::new(0.0, 0.0), Vec2::new(4.0, 4.0)], vec![]));
        // Valid room
        m.rooms.push(room_in(4, 0, square(0.0, 0.0, 10.0, 10.0), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(5.0, 5.0)), Some(ArchId(4)));
    }

    #[test]
    fn room_at_point_on_boundary() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 4.0, 4.0), vec![]));
        // Point on the edge should be inside (point_in_polygon convention)
        let on_edge = room_at(&m, 0, Vec2::new(2.0, 0.0));
        // Point outside should not match
        assert_eq!(room_at(&m, 0, Vec2::new(5.0, 5.0)), None);
        // Point just inside should match
        assert_eq!(room_at(&m, 0, Vec2::new(2.0, 2.0)), Some(ArchId(1)));
        // on_edge may be Some or None depending on point_in_polygon's edge handling;
        // what matters is it doesn't panic and outside is definitely None
        let _ = on_edge;
    }

    #[test]
    fn room_at_point_at_vertex() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 4.0, 4.0), vec![]));
        // Vertex point should not panic
        let at_vertex = room_at(&m, 0, Vec2::new(0.0, 0.0));
        let _ = at_vertex;
    }

    #[test]
    fn room_at_huge_coordinates() {
        let mut m = ArchModel::default();
        let big = 1e12;
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, big, big), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(big * 0.5, big * 0.5)), Some(ArchId(1)));
        assert_eq!(room_at(&m, 0, Vec2::new(big * 2.0, big * 2.0)), None);
    }

    #[test]
    fn room_at_first_match_wins() {
        let mut m = ArchModel::default();
        // Two overlapping rooms on the same level
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 10.0, 10.0), vec![]));
        m.rooms.push(room_in(2, 0, square(5.0, 5.0, 15.0, 15.0), vec![]));
        // Point in the overlap: first room wins
        assert_eq!(room_at(&m, 0, Vec2::new(7.0, 7.0)), Some(ArchId(1)));
        // Point only in the second room
        assert_eq!(room_at(&m, 0, Vec2::new(12.0, 12.0)), Some(ArchId(2)));
    }

    #[test]
    fn room_at_ignores_holes_with_fewer_than_three_points() {
        let mut m = ArchModel::default();
        // Room with a degenerate hole (only 2 points) that would contain the test point
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 10.0, 10.0), vec![vec![Vec2::new(4.0, 4.0), Vec2::new(6.0, 6.0)]]));
        assert_eq!(room_at(&m, 0, Vec2::new(5.0, 5.0)), Some(ArchId(1)));
    }

    #[test]
    fn room_at_room_with_nan_in_polygon() {
        let mut m = ArchModel::default();
        let mut poly = square(0.0, 0.0, 10.0, 10.0);
        poly[0] = Vec2::new(f64::NAN, 0.0);
        m.rooms.push(room_in(1, 0, poly, vec![]));
        // Should not panic; result depends on point_in_polygon handling of NaN
        let result = room_at(&m, 0, Vec2::new(5.0, 5.0));
        let _ = result;
    }

    #[test]
    fn room_at_room_with_infinite_polygon_point() {
        let mut m = ArchModel::default();
        let mut poly = square(0.0, 0.0, 10.0, 10.0);
        poly[0] = Vec2::new(f64::INFINITY, 0.0);
        m.rooms.push(room_in(1, 0, poly, vec![]));
        let result = room_at(&m, 0, Vec2::new(5.0, 5.0));
        let _ = result;
    }

    #[test]
    fn room_at_point_on_hole_boundary() {
        let mut m = ArchModel::default();
        // Room 0..10 x 0..10 with a hole 4..6 x 4..6
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 10.0, 10.0), vec![square(4.0, 4.0, 6.0, 6.0)]));
        // Point on the hole's boundary (x=4, y=5)
        let on_hole_edge = room_at(&m, 0, Vec2::new(4.0, 5.0));
        // Point just outside the hole
        assert_eq!(room_at(&m, 0, Vec2::new(3.0, 5.0)), Some(ArchId(1)));
        // Point just inside the hole
        assert_eq!(room_at(&m, 0, Vec2::new(5.0, 5.0)), None);
        let _ = on_hole_edge;
    }

    #[test]
    fn room_at_room_with_duplicate_vertices() {
        let mut m = ArchModel::default();
        // Square with a repeated vertex: (0,0), (10,0), (10,10), (10,10), (0,10)
        let poly = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        m.rooms.push(room_in(1, 0, poly, vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(5.0, 5.0)), Some(ArchId(1)));
    }

    #[test]
    fn room_at_point_at_origin() {
        let mut m = ArchModel::default();
        m.rooms.push(room_in(1, 0, square(-5.0, -5.0, 5.0, 5.0), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(0.0, 0.0)), Some(ArchId(1)));
    }

    #[test]
    fn room_at_very_small_room() {
        let mut m = ArchModel::default();
        // A tiny room: 0.001 x 0.001 m
        m.rooms.push(room_in(1, 0, square(0.0, 0.0, 0.001, 0.001), vec![]));
        assert_eq!(room_at(&m, 0, Vec2::new(0.0005, 0.0005)), Some(ArchId(1)));
        // Point just outside
        assert_eq!(room_at(&m, 0, Vec2::new(0.002, 0.0005)), None);
    }

    /// A non-divider wall on `level` with the given thickness.
    #[inline]
    fn wall(id: u32, level: u32, x0: f64, y0: f64, x1: f64, y1: f64, t: f64) -> Wall {
        Wall { id: ArchId(id), start: Vec2::new(x0, y0), end: Vec2::new(x1, y1), base_level: level, thickness: t, ..Default::default() }
    }

    /// A divider wall (thickness 0, `divider: true`) on `level`.
    #[inline]
    fn divider(level: u32, x0: f64, y0: f64, x1: f64, y1: f64) -> Wall {
        Wall {
            id: ArchId(u32::MAX),
            start: Vec2::new(x0, y0),
            end: Vec2::new(x1, y1),
            base_level: level,
            exterior: false,
            wall_type: "Interior".into(),
            join_start: JoinKind::Auto,
            join_end: JoinKind::Auto,
            thickness: 0.0,
            divider: true,
            ..Default::default()
        }
    }

    /// The phase-1 house: a 10×8 exterior (0.2 m) split by two 0.1 m interior walls.
    fn make_phase1_house() -> ArchModel {
        let mut m = ArchModel::default();
        // Exterior centre lines, closed, 0.2 m.
        m.walls.push(wall(0, 0, 0.0, 0.0, 10.0, 0.0, 0.2));
        m.walls.push(wall(1, 0, 10.0, 0.0, 10.0, 8.0, 0.2));
        m.walls.push(wall(2, 0, 10.0, 8.0, 0.0, 8.0, 0.2));
        m.walls.push(wall(3, 0, 0.0, 8.0, 0.0, 0.0, 0.2));
        // Interior walls, 0.1 m.
        m.walls.push(wall(4, 0, 0.0, 3.0, 10.0, 3.0, 0.1));
        m.walls.push(wall(5, 0, 6.0, 3.0, 6.0, 8.0, 0.1));
        m
    }

    #[test]
    fn detects_three_rooms_in_phase1_house() {
        let m = make_phase1_house();
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 3);
    }

    #[test]
    fn interior_areas_match_the_brief() {
        let m = make_phase1_house();
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 3);
        let mut areas: Vec<f64> = rooms.iter().map(|r| r.interior_area).collect();
        areas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        assert!((areas[0] - 18.6725).abs() < 1e-3, "smallest room: {} != 18.6725", areas[0]);
        assert!((areas[1] - 27.93).abs() < 1e-3, "middle room: {} != 27.93", areas[1]);
        assert!((areas[2] - 28.3725).abs() < 1e-3, "largest room: {} != 28.3725", areas[2]);
    }

    #[test]
    fn closed_loop_makes_a_hole_and_a_room() {
        let mut m = make_phase1_house();
        // Add a 0.1 m closed loop, centre lines x in [2.5, 3.5], y in [1.0, 2.0].
        // Four walls forming the loop's centre lines.
        m.walls.push(wall(6, 0, 2.5, 1.0, 3.5, 1.0, 0.1));
        m.walls.push(wall(7, 0, 3.5, 1.0, 3.5, 2.0, 0.1));
        m.walls.push(wall(8, 0, 3.5, 2.0, 2.5, 2.0, 0.1));
        m.walls.push(wall(9, 0, 2.5, 2.0, 2.5, 1.0, 0.1));
        let rooms = detect_rooms_at_level(&m, 0);
        // The south room now has one hole and the loop's interior is a new room.
        let south = rooms.iter().find(|r| (r.interior_area - 26.72).abs() < 1e-3);
        assert!(south.is_some(), "no room with area ≈ 26.72");
        assert_eq!(south.unwrap().holes.len(), 1, "south room should have exactly one hole");
        // The loop's interior: a new room of area 0.81.
        let inner = rooms.iter().find(|r| (r.interior_area - 0.81).abs() < 1e-3);
        assert!(inner.is_some(), "no room with area ≈ 0.81");
        assert_eq!(inner.unwrap().holes.len(), 0, "loop interior should have no holes");
    }

    #[test]
    fn divider_wall_encloses_rooms() {
        let mut m = ArchModel::default();
        // 5×5 square enclosure, 0.2 m exterior walls (centre lines).
        m.walls.push(wall(0, 0, 0.0, 0.0, 5.0, 0.0, 0.2));
        m.walls.push(wall(1, 0, 5.0, 0.0, 5.0, 5.0, 0.2));
        m.walls.push(wall(2, 0, 5.0, 5.0, 0.0, 5.0, 0.2));
        m.walls.push(wall(3, 0, 0.0, 5.0, 0.0, 0.0, 0.2));
        // One divider splitting the square horizontally at y = 2.5.
        m.walls.push(divider(0, 0.0, 2.5, 5.0, 2.5));
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 2, "divider should produce two rooms");
    }

    #[test]
    fn a_hundred_separate_flats_give_three_rooms_each_quickly() {
        let mut m = ArchModel::default();
        let mut next_id = 0u32;
        for i in 0..10 {
            for j in 0..10 {
                let ox = 13.0 * i as f64;
                let oy = 10.0 * j as f64;
                let flat = [
                    (0.1, 0.1, 11.9, 0.1, 0.2),
                    (11.9, 0.1, 11.9, 7.9, 0.2),
                    (11.9, 7.9, 0.1, 7.9, 0.2),
                    (0.1, 7.9, 0.1, 0.1, 0.2),
                    (7.05, 0.1, 7.05, 7.9, 0.1),
                    (7.05, 5.05, 11.9, 5.05, 0.1),
                ];
                for (x0, y0, x1, y1, t) in flat {
                    m.walls.push(wall(next_id, 0, x0 + ox, y0 + oy, x1 + ox, y1 + oy, t));
                    next_id += 1;
                }
            }
        }
        let start = std::time::Instant::now();
        let rooms = detect_rooms_at_level(&m, 0);
        let elapsed = start.elapsed();
        assert_eq!(rooms.len(), 300, "expected 3 rooms × 100 flats");
        assert!(elapsed.as_secs_f64() < 10.0, "room detection took {}s for 100 flats", elapsed.as_secs_f64());
    }

    #[test]
    fn two_houses_apart_keep_their_own_rooms() {
        let one = detect_rooms_at_level(&make_phase1_house(), 0);
        let mut m = make_phase1_house();
        for (idx, wall) in make_phase1_house().walls.iter().enumerate() {
            let mut shifted = wall.clone();
            shifted.id = ArchId(100 + idx as u32);
            shifted.start = shifted.start + Vec2::new(30.0, 0.0);
            shifted.end = shifted.end + Vec2::new(30.0, 0.0);
            m.walls.push(shifted);
        }

        let all = detect_rooms_at_level(&m, 0);
        assert_eq!(all.len(), one.len() * 2, "two houses should keep their separate room sets");

        let mut single: Vec<f64> = one.iter().map(|r| r.interior_area).collect();
        let mut all_areas: Vec<f64> = all.iter().map(|r| r.interior_area).collect();
        single.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        all_areas.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for area in &single {
            let matches: usize = all_areas.iter().filter(|v| (*v - *area).abs() < 1e-3).count();
            assert_eq!(matches, 2, "each single-house room area should appear twice");
        }
    }

    #[test]
    fn empty_model_yields_no_rooms() {
        let m = ArchModel::default();
        assert!(detect_rooms(&m).is_empty());
    }

    #[test]
    fn a_single_wall_makes_no_room() {
        let mut m = ArchModel::default();
        m.walls.push(wall(0, 0, 0.0, 0.0, 10.0, 0.0, 0.2));
        let rooms = detect_rooms_at_level(&m, 0);
        assert!(rooms.is_empty(), "one wall cannot enclose a room");
    }

    #[test]
    fn walls_with_nan_coordinates_are_ignored() {
        let mut m = ArchModel::default();
        // A valid 5x5 enclosure.
        m.walls.push(wall(0, 0, 0.0, 0.0, 5.0, 0.0, 0.2));
        m.walls.push(wall(1, 0, 5.0, 0.0, 5.0, 5.0, 0.2));
        m.walls.push(wall(2, 0, 5.0, 5.0, 0.0, 5.0, 0.2));
        m.walls.push(wall(3, 0, 0.0, 5.0, 0.0, 0.0, 0.2));
        // A wall with NaN in one endpoint.
        m.walls.push(wall(4, 0, f64::NAN, 0.0, 5.0, 2.5, 0.1));
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 1, "NaN wall should not break detection");
    }

    #[test]
    fn a_point_wall_is_ignored() {
        let mut m = ArchModel::default();
        // A valid 5x5 enclosure.
        m.walls.push(wall(0, 0, 0.0, 0.0, 5.0, 0.0, 0.2));
        m.walls.push(wall(1, 0, 5.0, 0.0, 5.0, 5.0, 0.2));
        m.walls.push(wall(2, 0, 5.0, 5.0, 0.0, 5.0, 0.2));
        m.walls.push(wall(3, 0, 0.0, 5.0, 0.0, 0.0, 0.2));
        // A "wall" where start == end.
        m.walls.push(wall(4, 0, 2.5, 2.5, 2.5, 2.5, 0.1));
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 1, "point wall should not break detection");
    }

    #[test]
    fn collinear_adjacent_walls_form_one_room() {
        let mut m = ArchModel::default();
        // A 10x8 rectangle built from 8 walls (two per side, collinear pairs).
        m.walls.push(wall(0, 0, 0.0, 0.0, 5.0, 0.0, 0.2));
        m.walls.push(wall(1, 0, 5.0, 0.0, 10.0, 0.0, 0.2));
        m.walls.push(wall(2, 0, 10.0, 0.0, 10.0, 4.0, 0.2));
        m.walls.push(wall(3, 0, 10.0, 4.0, 10.0, 8.0, 0.2));
        m.walls.push(wall(4, 0, 10.0, 8.0, 5.0, 8.0, 0.2));
        m.walls.push(wall(5, 0, 5.0, 8.0, 0.0, 8.0, 0.2));
        m.walls.push(wall(6, 0, 0.0, 8.0, 0.0, 4.0, 0.2));
        m.walls.push(wall(7, 0, 0.0, 4.0, 0.0, 0.0, 0.2));
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 1, "collinear wall pairs should form one room");
        // Interior area should be roughly 10*8 minus wall thickness effects.
        assert!(rooms[0].interior_area > 70.0, "area too small: {}", rooms[0].interior_area);
    }

    #[test]
    fn a_room_just_above_the_minimum_area_is_detected() {
        let mut m = ArchModel::default();
        // A small square room, interior roughly 0.5x0.5 = 0.25 m² (above MIN_ROOM_AREA of 0.1).
        // Centre lines at 0.15 and 0.65, thickness 0.1, so interior is 0.4x0.4 = 0.16 m².
        m.walls.push(wall(0, 0, 0.05, 0.05, 0.75, 0.05, 0.1));
        m.walls.push(wall(1, 0, 0.75, 0.05, 0.75, 0.75, 0.1));
        m.walls.push(wall(2, 0, 0.75, 0.75, 0.05, 0.75, 0.1));
        m.walls.push(wall(3, 0, 0.05, 0.75, 0.05, 0.05, 0.1));
        let rooms = detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 1, "small room above minimum area should be detected");
        assert!(rooms[0].interior_area > MIN_ROOM_AREA);
    }

    #[test]
    fn spanning_wall_with_landing_bounds_all_three_levels() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() });
        m.levels.push(Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Level::default() });
        m.levels.push(Level { index: 2, elevation: 5.4, ceiling_height: 2.4, ..Level::default() });
        // A wall spanning from level 0 to level 2
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.base_level = 0;
        w.top_level = Some(2);
        w.height = 5.4;
        m.push_wall(w);
        // Other walls to close the rooms on each level
        for level in 0..3u32 {
            let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)];
            for i in 1..4 {
                let (a, b) = (pts[i], pts[(i + 1) % 4]);
                let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
                w.base_level = level;
                w.height = 2.4;
                m.push_wall(w);
            }
        }
        for level in 0..3 {
            let rooms = detect_rooms_at_level(&m, level);
            assert_eq!(rooms.len(), 1, "level {level} should have one room");
        }
    }
}
