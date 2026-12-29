//! Outer-face footprint for the roof generator.
//!
//! Computes the CCW outer boundary of a building level from the arch model: each
//! exterior, non-divider wall contributes its outer-face edge (the long poché edge
//! facing away from the building interior). Collinear runs are merged into a single
//! edge attributed to the first wall. The result is a simple, finite, bounded ring
//! (≤ 256 edges) used by the roof skeleton (phase 4).

use cadcraft_doc::{ArchId, ArchModel, Roof, RoofDirective, RoofPlane, Wall};
use cadcraft_geom::Vec2;

use crate::roof_cut::{self, IN_LINE, Spread};
use crate::roof_shape::Shaped;
use crate::roof_storeys::{Fit, open_parts};

/// One edge of the outer-face footprint, attributed to the wall it came from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FootprintEdge {
    /// The wall this edge belongs to.
    pub wall: ArchId,
    /// Start point of the edge.
    pub a: Vec2,
    /// End point of the edge.
    pub b: Vec2,
    /// Whether a higher storey stands along it: the roof ends there at the wall.
    pub against: bool,
}

impl FootprintEdge {
    pub(crate) fn new(wall: ArchId, a: Vec2, b: Vec2) -> Self {
        FootprintEdge { wall, a, b, against: false }
    }
}

/// The outer-face footprint of a building level: a CCW ring of points plus the
/// per-edge wall attribution.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Footprint {
    /// CCW outer ring points, no repeated first point.
    pub outer: Vec<Vec2>,
    /// Edges in ring order; `edges[i]` runs `outer[i]` → `outer[(i+1) % n]`.
    pub edges: Vec<FootprintEdge>,
    /// Outlines of the higher storeys that stand inside it, where its roof has a hole.
    pub holes: Vec<Vec<Vec2>>,
}

impl Footprint {
    /// The ring `outer` (counter-clockwise), its edge `i` belonging to the `i`th of `walls`.
    pub(crate) fn of(outer: Vec<Vec2>, walls: impl Iterator<Item = ArchId>) -> Footprint {
        let ends = outer.iter().copied().zip(outer.iter().copied().cycle().skip(1));
        let edges = walls.zip(ends).map(|(wall, (a, b))| FootprintEdge::new(wall, a, b)).collect();
        Footprint { outer, edges, holes: Vec::new() }
    }

    /// The ring of `edges`, each beginning where the one before it ends, with `holes` in it.
    pub(crate) fn round(edges: Vec<FootprintEdge>, holes: Vec<Vec<Vec2>>) -> Footprint {
        Footprint { outer: edges.iter().map(|e| e.a).collect(), edges, holes }
    }

    /// Whether a higher storey stands beside it.
    pub(crate) fn meets_storey(&self) -> bool {
        !self.holes.is_empty() || self.edges.iter().any(|e| e.against)
    }
}

/// Build the outer-face footprint of `level`.
///
/// Returns `None` when there are fewer than 3 exterior non-divider walls on the level,
/// the merged ring is not simple, any point is non-finite, or the ring has more than
/// 256 edges.
pub fn outer_footprint(model: &ArchModel, level: u32) -> Option<Footprint> {
    footprint_of(model, level, false)
}

/// The outer-face footprints of every building on `level`, the largest first (it is
/// [`outer_footprint`]'s): detached buildings such as a garage or a pool house follow it.
pub fn outer_footprints(model: &ArchModel, level: u32) -> Vec<Footprint> {
    footprints_of(model, level, false)
}

/// The edges of every building's footprint on `level` under one roof, for looking up the edges of a
/// wall; `outer` is the largest building's ring.
pub fn level_footprint(model: &ArchModel, level: u32) -> Option<Footprint> {
    under_one_roof(outer_footprints(model, level))
}

/// The footprints of a level's buildings as one: see [`level_footprint`].
pub(crate) fn under_one_roof(all: Vec<Footprint>) -> Option<Footprint> {
    let mut all = all.into_iter();
    let mut main = all.next()?;
    main.edges.extend(all.flat_map(|fp| fp.edges));
    Some(main)
}

/// The least floor a detached ring of outside walls needs to count as a building of its own, in
/// square metres; a smaller one is a planter or a chimney.
const MIN_BUILDING: f64 = 4.0;

/// Whether `w` is an eave wall of `level`'s roof: a wall standing on the level, or one whose
/// top is the level's ceiling. A wall spanning past the level is not.
fn is_eave_wall(model: &ArchModel, w: &Wall, level: u32) -> bool {
    if w.top_level.is_none() {
        return w.base_level == level;
    }
    model.levels.iter().find(|l| l.index == level).is_some_and(|l| (w.top_z(&model.levels) - (l.elevation + l.ceiling_height)).abs() <= 1e-6)
}

/// The footprint ring of `level`; with `eaves` only walls that carry the level's roof count.
fn footprint_of(model: &ArchModel, level: u32, eaves: bool) -> Option<Footprint> {
    footprints_of(model, level, eaves).into_iter().next()
}

/// [`footprint_of`] for every building on the level, the largest first. Empty when the largest has
/// no valid ring; a smaller one without one is left out.
pub(crate) fn footprints_of(model: &ArchModel, level: u32, eaves: bool) -> Vec<Footprint> {
    // A curved wall goes round the footprint as its facets, all of them that wall's edges.
    if crate::flat::has_curves(model) {
        let flat = crate::flat::flatten(model);
        let mut fps = footprints_of(&flat.model, level, eaves);
        for e in fps.iter_mut().flat_map(|fp| &mut fp.edges) {
            e.wall = flat.wall_of(e.wall);
        }
        return fps;
    }
    let on = |w: &Wall| if eaves { is_eave_wall(model, w, level) } else { crate::room::wall_on_level(model, w, level) };
    // 1. Exterior, non-divider walls on the level.
    let mut candidates: Vec<&Wall> =
        model.walls.iter().filter(|w| w.exterior && !w.divider && on(w) && w.start.is_finite() && w.end.is_finite()).collect();
    // A spanning wall from a lower level that a wall of this level's own covers end to end
    // (a split-entry front wall carried up under the upper wall) adds nothing to the ring.
    let covered = |w: &Wall, o: &Wall| {
        let d = o.end - o.start;
        let l2 = d.dot(d);
        w.top_level.is_some()
            && o.top_level.is_none()
            && l2 > 1e-18
            && [w.start, w.end].iter().all(|p| {
                let t = ((*p - o.start).dot(d) / l2).clamp(0.0, 1.0);
                (o.start + d * t).dist(*p) < 1e-6
            })
    };
    let all = candidates.clone();
    let covered_ids: Vec<ArchId> = all.iter().filter(|w| all.iter().any(|o| o.id != w.id && covered(w, o))).map(|w| w.id).collect();
    candidates.retain(|w| !covered_ids.contains(&w.id));
    if candidates.len() < 3 {
        return Vec::new();
    }

    // 2. Centre-line graph: give each connected building its own centroid (centre of its bounds).
    let centre_lines: Vec<FootprintEdge> = candidates.iter().map(|w| FootprintEdge::new(w.id, w.start, w.end)).collect();
    let centre_origin = ring_origin(&centre_lines);
    let kept = centre_lines.clone();
    let mut centroids: std::collections::BTreeMap<ArchId, Vec2> = std::collections::BTreeMap::new();
    for group in components(&kept, centre_origin) {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for e in group.iter().filter_map(|&i| kept.get(i)) {
            for p in [e.a, e.b] {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
        }
        let centroid = Vec2::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0);
        let group_edges: Vec<FootprintEdge> = group.iter().filter_map(|&i| kept.get(i).cloned()).collect();
        for e in &group_edges {
            centroids.insert(e.wall, centroid);
        }
        // A closed centre-line ring says exactly which side of each wall is inside, which
        // the bounds centre cannot for concave buildings: aim at a point on the inner side.
        if let Some(ring) = walk_ring(&group_edges, centre_origin) {
            let pts: Vec<Vec2> = ring.iter().map(|e| e.a).collect();
            let sign = if crate::join::polygon_area(&pts) >= 0.0 { 1.0 } else { -1.0 };
            for e in &ring {
                let d = e.b - e.a;
                let len = d.len();
                if len < 1e-12 {
                    continue;
                }
                let mid = Vec2::new((e.a.x + e.b.x) / 2.0, (e.a.y + e.b.y) / 2.0);
                let inner = d.perp() * (sign / len);
                centroids.insert(e.wall, mid + inner);
            }
        }
    }
    let walls: Vec<&Wall> = candidates.iter().copied().filter(|w| centroids.contains_key(&w.id)).collect();

    // 3. Solved poché rings. A dangling stub that does not run along another wall would
    // only distort the corner joins, so it is left out; an overlapping wall stays.
    let mut live = centre_lines.clone();
    prune_spurs(&mut live, centre_origin);
    let along_another = |w: &Wall| {
        let mid = Vec2::new((w.start.x + w.end.x) / 2.0, (w.start.y + w.end.y) / 2.0);
        candidates.iter().any(|o| {
            o.id != w.id && {
                let d = o.end - o.start;
                let l2 = d.dot(d);
                l2 > 1e-18 && {
                    let t = ((mid - o.start).dot(d) / l2).clamp(0.0, 1.0);
                    let off = o.start + d * t - mid;
                    off.dot(off) < 1e-12
                }
            }
        })
    };
    // Only the outside walls shape the outline: an inside wall that ends on one of its corners would bend the joins
    // there. The joins need the walls and the levels alone.
    let shaping = |w: &&Wall| live.iter().any(|e| e.wall == w.id) || along_another(w);
    let outside = model.walls.iter().filter(|w| candidates.iter().any(|c| c.id == w.id)).filter(shaping).cloned().collect();
    let shapes = crate::join::solve_joins(&ArchModel { walls: outside, levels: model.levels.clone(), ..Default::default() });

    // 4. One outer-face edge per wall.
    let mut edges: Vec<FootprintEdge> = Vec::with_capacity(walls.len());
    for wall in &walls {
        let Some(shape) = shapes.iter().find(|s| s.id == wall.id) else {
            continue;
        };
        let Some(centroid) = centroids.get(&wall.id) else {
            continue;
        };
        let Some((a, b)) = outer_face_edge(&shape.polygon, wall, centroid) else {
            continue;
        };
        if !a.is_finite() || !b.is_finite() || a.near(b, 1e-9) {
            continue;
        }
        edges.push(FootprintEdge::new(wall.id, a, b));
    }
    if edges.len() < 3 {
        return Vec::new();
    }

    // 5. Candidate rings, one per connected component, the largest first.
    let origin = ring_origin(&edges);
    let mut rings: Vec<(f64, Vec<FootprintEdge>)> = Vec::new();
    for group in components(&edges, origin) {
        let mut group_edges: Vec<FootprintEdge> = group.iter().filter_map(|&i| edges.get(i).cloned()).collect();
        prune_spurs(&mut group_edges, origin);
        let Some(mut ring) = walk_ring(&group_edges, origin) else {
            continue;
        };
        merge_straight(&mut ring, 0.0);
        if ring.len() < 3 {
            continue;
        }
        let pts: Vec<Vec2> = ring.iter().map(|e| e.a).collect();
        let area = crate::poly::ring_area(&pts).abs();
        if area.is_finite() {
            rings.push((area, ring));
        }
    }
    rings.sort_by(|(a, r), (b, q)| b.total_cmp(a).then(q.len().cmp(&r.len())));
    let mut rings = rings.into_iter();
    let main = match rings.next() {
        Some((_, ring)) => ring,
        // Overlapping or T-joined walls leave no clean cycle: join the edge starts in angular
        // order instead (the ring is still checked for simplicity below).
        None => match angular_ring(&edges).filter(|_| !walls_cross(&walls)) {
            Some(ring) => ring,
            None => return Vec::new(),
        },
    };
    let Some(main) = valid_footprint(main, &candidates) else { return Vec::new() };
    let mut found = vec![main];
    for (_, ring) in rings.filter(|(area, _)| *area >= MIN_BUILDING) {
        let Some(fp) = valid_footprint(ring, &candidates) else { continue };
        // A ring inside another is its courtyard, not a building beside it.
        let apart = |o: &Footprint| !fp.outer.iter().any(|p| ring_contains(&o.outer, *p)) && !o.outer.iter().any(|p| ring_contains(&fp.outer, *p));
        if found.iter().all(apart) {
            found.push(fp);
        }
    }
    found
}

/// `ring` as a footprint when it is simple, bounded and no candidate wall runs through it;
/// counter-clockwise.
fn valid_footprint(mut ring: Vec<FootprintEdge>, candidates: &[&Wall]) -> Option<Footprint> {
    let raw: Vec<Vec2> = ring.iter().map(|e| e.a).collect();
    if raw.len() > 256 || raw.iter().any(|p| !p.is_finite()) || !crate::poly::is_simple(&raw) {
        return None;
    }

    // Reject if any candidate wall lies strictly inside the footprint ring (crossing the building).
    let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = ring.iter().map(|e| e.wall).collect();
    if candidates.iter().any(|w| wall_inside_ring(w, &raw, &ring_walls)) {
        return None;
    }

    // Orient CCW: the points are the edges' starts, so both turn round together.
    if crate::join::polygon_area(&raw) < 0.0 {
        ring.reverse();
        for e in &mut ring {
            std::mem::swap(&mut e.a, &mut e.b);
        }
    }
    Some(Footprint { outer: ring.iter().map(|e| e.a).collect(), edges: ring, holes: Vec::new() })
}

/// Whether two of the walls cross between their ends: no outline runs along both.
fn walls_cross(walls: &[&Wall]) -> bool {
    let apart = |w: &Wall, o: &Wall| {
        let d = (w.end - w.start).normalized();
        let (a, b) = (d.cross(o.start - w.start), d.cross(o.end - w.start));
        let clear = (w.thickness + o.thickness).max(1e-6);
        a.min(b) > -clear || a.max(b) < clear
    };
    walls.iter().enumerate().any(|(i, w)| walls.iter().skip(i + 1).any(|o| !apart(w, o) && !apart(o, w)))
}

/// Fallback ring for edge sets with no connected cycle: edges ordered by the angle of their
/// midpoint around the bounds centre, each re-run from its start to the next start.
fn angular_ring(edges: &[FootprintEdge]) -> Option<Vec<FootprintEdge>> {
    let origin = ring_origin(edges);
    let (mut max_x, mut max_y) = (origin.x, origin.y);
    for p in edges.iter().flat_map(|e| [e.a, e.b]) {
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    let centre = Vec2::new((origin.x + max_x) / 2.0, (origin.y + max_y) / 2.0);
    let mut tagged: Vec<(f64, &FootprintEdge)> = edges
        .iter()
        .map(|e| {
            let v = Vec2::new((e.a.x + e.b.x) / 2.0, (e.a.y + e.b.y) / 2.0) - centre;
            (v.y.atan2(v.x), e)
        })
        .collect();
    tagged.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<FootprintEdge> = Vec::with_capacity(tagged.len());
    for (_, e) in tagged {
        if let Some(last) = merged.last_mut() {
            let (v1, v2) = (last.b - last.a, e.b - e.a);
            if last.b.near(e.a, 1e-6) && v1.cross(v2).abs() <= 1e-9 * (v1.len() * v2.len()) && v1.dot(v2) > 0.0 {
                last.b = e.b;
                continue;
            }
        }
        merged.push(e.clone());
    }
    let n = merged.len();
    if n < 3 {
        return None;
    }
    let starts: Vec<Vec2> = merged.iter().map(|e| e.a).collect();
    Some(merged.iter().enumerate().filter_map(|(i, e)| Some(FootprintEdge::new(e.wall, e.a, *starts.get((i + 1) % n)?))).collect())
}

/// Distance from `p` to segment `a`-`b`.
fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    crate::poly::point_segment_dist(p, a, b)
}

/// Distance from `p` to the ring boundary (min over its edges).
fn ring_boundary_dist(ring: &[Vec2], p: Vec2) -> f64 {
    if ring.is_empty() {
        return f64::INFINITY;
    }
    let n = ring.len();
    let mut min_d = f64::INFINITY;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let d = seg_dist(p, a, b);
        if d < min_d {
            min_d = d;
        }
    }
    min_d
}

/// Even-odd point-in-polygon (orientation independent).
fn ring_contains(ring: &[Vec2], p: Vec2) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let pi = ring[i];
        let pj = ring[j];
        if (pi.y > p.y) != (pj.y > p.y) {
            let x_int = (pj.x - pi.x) * (p.y - pi.y) / (pj.y - pi.y) + pi.x;
            if p.x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// True when `wall` lies inside `ring` instead of on it: its centre-line midpoint is
/// strictly inside and more than `wall.thickness / 2.0 + 1e-3` from the boundary.
fn wall_inside_ring(wall: &cadcraft_doc::Wall, ring: &[Vec2], ring_walls: &std::collections::BTreeSet<cadcraft_doc::ArchId>) -> bool {
    if ring_walls.contains(&wall.id) {
        return false;
    }
    let mid = Vec2::new((wall.start.x + wall.end.x) / 2.0, (wall.start.y + wall.end.y) / 2.0);
    if !mid.is_finite() {
        return false;
    }
    if !ring_contains(ring, mid) {
        return false;
    }
    let dist = ring_boundary_dist(ring, mid);
    if !dist.is_finite() {
        return false;
    }
    let threshold = wall.thickness / 2.0 + 1e-3;
    dist > threshold
}

/// The long poché edge of `ring` that faces away from the building `centroid`.
///
/// A candidate edge must be roughly parallel to the wall's centre line and lie on the
/// outer side of that line (the side opposite the centroid). The most parallel, most
/// outer candidate wins.
fn outer_face_edge(ring: &[Vec2], wall: &Wall, centroid: &Vec2) -> Option<(Vec2, Vec2)> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    let Some(dir) = crate::wall::wall_dir(wall) else {
        return None;
    };
    let centre_mid = Vec2::new((wall.start.x + wall.end.x) / 2.0, (wall.start.y + wall.end.y) / 2.0);
    let to_centroid = *centroid - centre_mid;
    let perp = dir.perp();
    // Outer side = the side of the centre line opposite the centroid.
    let outer_side = if to_centroid.dot(perp) > 0.0 { -perp } else { perp };

    let mut best: Option<(f64, (Vec2, Vec2))> = None;
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        if !a.is_finite() || !b.is_finite() {
            continue;
        }
        let edge_vec = b - a;
        let len = edge_vec.len();
        if len < 1e-12 {
            continue;
        }
        let edge_dir = edge_vec / len;
        // The outer face runs against a wall that was drawn clockwise round the building.
        let parallel = edge_dir.dot(dir).abs();
        let mid = Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let side = (mid - centre_mid).dot(outer_side);
        if parallel > 0.5 && side > 0.0 {
            let score = parallel * side;
            if best.map_or(true, |b| score > b.0) {
                best = Some((score, (a, b)));
            }
        }
    }
    best.map(|(_, e)| e)
}

/// Micron-quantised vertex key of `p`, relative to `origin` so georeferenced
/// coordinates do not saturate the integer range.
#[allow(dead_code)]
fn vkey(p: Vec2, origin: Vec2) -> (i64, i64) {
    (((p.x - origin.x) / 1e-6).round() as i64, ((p.y - origin.y) / 1e-6).round() as i64)
}

/// Bounds-minimum of all finite endpoints (the `origin` for [`vkey`]).
#[allow(dead_code)]
fn ring_origin(edges: &[FootprintEdge]) -> Vec2 {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    for p in edges.iter().flat_map(|e| [e.a, e.b]) {
        if p.is_finite() {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
        }
    }
    if min_x.is_finite() && min_y.is_finite() { Vec2::new(min_x, min_y) } else { Vec2::ZERO }
}

/// Repeatedly drop degenerate edges and edges ending at a dangling (single-end) vertex.
/// Vertices with three or more ends are kept; `walk_ring` rejects them.
#[allow(dead_code)]
fn prune_spurs(edges: &mut Vec<FootprintEdge>, origin: Vec2) {
    loop {
        let mut counts: std::collections::BTreeMap<(i64, i64), usize> = std::collections::BTreeMap::new();
        for e in edges.iter() {
            for k in [vkey(e.a, origin), vkey(e.b, origin)] {
                *counts.entry(k).or_insert(0) += 1;
            }
        }
        let before = edges.len();
        edges.retain(|e| {
            let (ka, kb) = (vkey(e.a, origin), vkey(e.b, origin));
            ka != kb && counts.get(&ka).is_some_and(|&c| c >= 2) && counts.get(&kb).is_some_and(|&c| c >= 2)
        });
        if edges.len() == before {
            break;
        }
    }
}

/// Connected components of the edge graph, as edge-index groups sorted by first index.
#[allow(dead_code)]
fn components(edges: &[FootprintEdge], origin: Vec2) -> Vec<Vec<usize>> {
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while let Some(&p) = parent.get(i) {
            if p == i {
                break;
            }
            let gp = parent.get(p).copied().unwrap_or(p);
            if let Some(slot) = parent.get_mut(i) {
                *slot = gp;
            }
            i = gp;
        }
        i
    }
    let mut ids: std::collections::BTreeMap<(i64, i64), usize> = std::collections::BTreeMap::new();
    let mut ends = Vec::with_capacity(edges.len());
    for e in edges {
        let mut id_of = |k: (i64, i64)| {
            let next = ids.len();
            *ids.entry(k).or_insert(next)
        };
        let ia = id_of(vkey(e.a, origin));
        let ib = id_of(vkey(e.b, origin));
        ends.push((ia, ib));
    }
    let mut parent: Vec<usize> = (0..ids.len()).collect();
    for &(ia, ib) in &ends {
        let (ra, rb) = (find(&mut parent, ia), find(&mut parent, ib));
        if ra != rb {
            if let Some(slot) = parent.get_mut(rb) {
                *slot = ra;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for (i, &(ia, _)) in ends.iter().enumerate() {
        let root = find(&mut parent, ia);
        groups.entry(root).or_default().push(i);
    }
    let mut out: Vec<Vec<usize>> = groups.into_values().collect();
    out.sort_by_key(|g| g.first().copied().unwrap_or(usize::MAX));
    out
}

/// Walk `edges` (spurs already pruned) into one closed, consistently oriented ring.
#[allow(dead_code)]
fn walk_ring(edges: &[FootprintEdge], origin: Vec2) -> Option<Vec<FootprintEdge>> {
    if edges.len() < 3 {
        return None;
    }
    let mut at: std::collections::BTreeMap<(i64, i64), Vec<usize>> = std::collections::BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        let (ka, kb) = (vkey(e.a, origin), vkey(e.b, origin));
        if ka == kb {
            return None;
        }
        at.entry(ka).or_default().push(i);
        at.entry(kb).or_default().push(i);
    }
    for list in at.values() {
        match list.as_slice() {
            [x, y] if x != y => {}
            _ => return None,
        }
    }
    let first = edges.first()?;
    let start = vkey(first.a, origin);
    let mut current = vkey(first.b, origin);
    let mut used = vec![false; edges.len()];
    *used.get_mut(0)? = true;
    let mut ring = vec![first.clone()];
    while current != start {
        let next = at.get(&current)?.iter().copied().find(|&i| !used.get(i).copied().unwrap_or(true))?;
        *used.get_mut(next)? = true;
        let e = edges.get(next)?;
        let oriented = if vkey(e.a, origin) == current { e.clone() } else { FootprintEdge::new(e.wall, e.b, e.a) };
        current = vkey(oriented.b, origin);
        ring.push(oriented);
    }
    if used.iter().any(|u| !u) {
        return None;
    }
    Some(ring)
}

/// Drop vertices where two consecutive edges are collinear and continue in the same direction, both along eaves or both
/// at a higher storey. Those of two walls may be `off` a common line.
pub(crate) fn merge_straight(ring: &mut Vec<FootprintEdge>, off: f64) {
    const TOL: f64 = 1e-6;
    'outer: loop {
        let n = ring.len();
        if n <= 3 {
            return;
        }
        for i in 0..n {
            let j = (i + 1) % n;
            let (Some(prev), Some(next)) = (ring.get(i), ring.get(j)) else {
                return;
            };
            if prev.against != next.against {
                continue;
            }
            let (pa, pb) = (prev.a, prev.b);
            if (pb.x - next.a.x) * (pb.x - next.a.x) + (pb.y - next.a.y) * (pb.y - next.a.y) >= TOL * TOL {
                continue;
            }
            let v1 = pb - pa;
            let v2 = next.b - next.a;
            let whole = next.b - pa;
            // The facets of a curved wall belong to one wall and stay.
            let off = if prev.wall == next.wall { off.min(10.0 * TOL) } else { off };
            let in_line = v1.cross(v2).abs() <= 1e-9 * (v1.len() * v2.len()) || whole.cross(v1).abs() <= off * whole.len();
            if in_line && v1.dot(v2) > 0.0 {
                let nb = next.b;
                if let Some(p) = ring.get_mut(i) {
                    p.b = nb;
                }
                ring.remove(j);
                continue 'outer;
            }
        }
        return;
    }
}

/// Outset the footprint ring uniformly by `overhang` (outward) and re-attribute each
/// new edge to the nearest original footprint edge, keeping its wall attribution.
///
/// A non-finite or negative `overhang` returns [`RoofError::Degenerate`; a zero
/// `overhang` returns a clone of the input unchanged. A failed outset, a ring with
/// fewer than three points, a non-finite point, or a self-crossing ring maps to the
/// corresponding [`RoofError`] (never a partial footprint).
pub fn outset_footprint(fp: &Footprint, overhang: f64) -> Result<Footprint, RoofError> {
    if overhang < 0.0 || !overhang.is_finite() {
        return Err(RoofError::Degenerate);
    }
    if overhang == 0.0 {
        return Ok(fp.clone());
    }
    let region = match cadcraft_geom::outset(&fp.outer, &[], overhang) {
        Ok(region) => region,
        Err(_) => return Err(RoofError::Skeleton),
    };
    let outer = region.outer;
    if outer.len() < 3 {
        return Err(RoofError::Degenerate);
    }
    for p in &outer {
        if !p.is_finite() {
            return Err(RoofError::Degenerate);
        }
    }
    if !crate::poly::is_simple(&outer) {
        return Err(RoofError::BadFootprint);
    }
    let outer = crate::poly::ensure_ccw(&outer);
    let n = outer.len();
    let mut edges: Vec<FootprintEdge> = Vec::with_capacity(n);
    for i in 0..n {
        let a = outer[i];
        let b = outer[(i + 1) % n];
        let mid = Vec2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let (mut best_j, mut best_d) = (0usize, f64::INFINITY);
        for (j, fe) in fp.edges.iter().enumerate() {
            let d = crate::poly::point_segment_dist(mid, fe.a, fe.b);
            if d < best_d {
                best_d = d;
                best_j = j;
            }
        }
        edges.push(FootprintEdge::new(fp.edges[best_j].wall, a, b));
    }
    Ok(Footprint { outer, edges, holes: Vec::new() })
}

/// One slope per `fp.edges`.
///
/// A `RoofDirective::Gable` wall yields a vertical face (`f64::INFINITY`). Otherwise
/// the wall's `roof_pitch` (rise) over the roof's run, falling back to `roof.slope()`
/// when the pitch is non-finite or the run is not positive.
pub fn wall_slopes(model: &ArchModel, _level: u32, fp: &Footprint, roof: &Roof) -> Vec<f64> {
    let gable = |edge: &FootprintEdge| edge.against || model.wall(edge.wall).is_some_and(|w| w.roof_directive == RoofDirective::Gable);
    // The part of a building beside a higher storey slopes from its own sides when all of them are to be gables.
    let sloped = fp.meets_storey() && fp.edges.iter().all(gable);
    let slopes = fp.edges.iter().zip(pitch_slopes(model, fp, roof));
    slopes.map(|(edge, slope)| if edge.against || (gable(edge) && !sloped) { f64::INFINITY } else { slope }).collect()
}

/// The slope each edge's wall asks for, gable or not.
pub(crate) fn pitch_slopes(model: &ArchModel, fp: &Footprint, roof: &Roof) -> Vec<f64> {
    let default_slope = roof.slope();
    fp.edges
        .iter()
        .map(|edge| {
            let Some(wall) = model.wall(edge.wall) else {
                return default_slope;
            };
            let pitch = wall.roof_pitch.unwrap_or(roof.pitch_rise);
            if pitch.is_finite() && roof.pitch_run.is_finite() && roof.pitch_run > 0.0 { pitch / roof.pitch_run } else { default_slope }
        })
        .collect()
}

/// Highest-level index reached by an exterior, non-divider wall.
///
/// The wall's effective level is its `top_level` when set and known, otherwise its
/// `base_level`; a wall naming a missing level counts its base level. The winner is the
/// level with the highest elevation, then the higher index on a tie. When no exterior,
/// non-divider wall exists, we fall back to the highest-elevation level in the model.
pub fn top_level(model: &ArchModel) -> u32 {
    let mut best_index = 0;
    let mut best_elevation = f64::NEG_INFINITY;
    let mut saw_wall = false;

    for wall in &model.walls {
        if !wall.exterior || wall.divider {
            continue;
        }
        saw_wall = true;

        let reached = match wall.top_level {
            Some(top) if model.level(top).is_some() => top,
            _ => wall.base_level,
        };
        let Some(level) = model.level(reached) else {
            continue;
        };
        if !level.elevation.is_finite() {
            continue;
        }

        if level.elevation > best_elevation || (level.elevation == best_elevation && reached > best_index) {
            best_elevation = level.elevation;
            best_index = reached;
        }
    }

    if saw_wall && best_elevation.is_finite() {
        return best_index;
    }

    for level in &model.levels {
        if !level.elevation.is_finite() {
            continue;
        }
        if level.elevation > best_elevation || (level.elevation == best_elevation && level.index > best_index) {
            best_elevation = level.elevation;
            best_index = level.index;
        }
    }

    if best_elevation.is_finite() { best_index } else { 0 }
}

/// Errors from building roof geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoofError {
    /// No exterior, non-divider walls on the level to build a roof from.
    NoWalls,
    /// The outer-face footprint could not be built (self-crossing, too many edges, non-simple).
    BadFootprint,
    /// The roof skeleton could not be built or failed its invariant checks.
    Skeleton,
    /// The resulting roof has more planes than [`cadcraft_doc::MAX_ROOF_PLANES`].
    TooComplex,
    /// A degenerate geometry: a non-finite node, or no usable roof planes.
    Degenerate,
    /// A higher storey stands on all of the level.
    Covered,
    /// The outside walls of a higher storey on the level stand round no outline that the roof could end at.
    OpenStorey,
    /// The roof's style does not fit the building; the reason, for the user.
    Shape(&'static str),
}

impl RoofError {
    /// Whether only the roof's style stands in the way.
    pub fn is_shape(&self) -> bool {
        matches!(self, RoofError::Shape(_))
    }
}

impl std::fmt::Display for RoofError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                RoofError::NoWalls => "no exterior walls on the level to build a roof from",
                RoofError::BadFootprint => "the outer-face footprint could not be built",
                RoofError::Skeleton => "the roof skeleton could not be built or failed its checks",
                RoofError::TooComplex => "the roof has too many planes to be stored",
                RoofError::Degenerate => "the roof geometry is degenerate",
                RoofError::Covered => "a higher storey stands on all of this level, so nothing of it is left to roof",
                RoofError::OpenStorey => {
                    "the outside walls of a higher storey on this level do not stand round one clear outline, so the roof cannot end at them"
                }
                RoofError::Shape(why) => why,
            }
        )
    }
}

impl std::error::Error for RoofError {}

/// The geometry of a roof built from the skeleton: the skeleton itself, the footprint it
/// was built from, the per-edge slopes, and the per-edge eave elevations.
///
/// `skel.nodes[i].time` is the rise above the eave (the skeleton is weighted by `1 / slope`),
/// so a node's elevation is `eave_z + time`.
#[derive(Clone, Debug, PartialEq)]
pub struct RoofGeom {
    /// The roof skeleton built from the footprint.
    pub skel: cadcraft_geom::Skeleton,
    /// The outer-face footprint the skeleton was built from.
    pub fp: Footprint,
    /// Per-edge slope (rise/run); `f64::INFINITY` for a gable end (zero-area face).
    pub slopes: Vec<f64>,
    /// Per-edge eave elevation: level elevation + owning wall height.
    pub eave_z: Vec<f64>,
    /// What the slopes are cut off at, when they are made over an outline wider than the roof.
    pub(crate) cut: Option<Box<Cut>>,
}

/// The roof's own outline, with its slopes, and how the wider one that its slopes are made over stems from it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cut {
    real: Spread,
    slopes: Vec<f64>,
    wide: Spread,
}

/// The grids (metres) an outline whose skeleton fails is tried on, finest first.
const SNAP_GRIDS: [f64; 3] = [1e-5, 1e-4, 1e-3];

/// `fp` with its points on a grid, and edges that are in line on it joined.
fn snapped(fp: &Footprint, grid: f64) -> Footprint {
    let on = |p: Vec2| Vec2::new((p.x / grid).round() * grid, (p.y / grid).round() * grid);
    let mut edges: Vec<FootprintEdge> = fp.edges.iter().map(|e| FootprintEdge { a: on(e.a), b: on(e.b), ..e.clone() }).collect();
    edges.retain(|e| e.a.dist(e.b) > grid);
    merge_straight(&mut edges, if fp.meets_storey() { IN_LINE } else { 0.0 });
    let holes = fp.holes.iter().map(|h| h.iter().map(|p| on(*p)).collect()).collect();
    Footprint { outer: edges.iter().map(|e| e.a).collect(), edges, holes }
}

/// The slope of every edge of an outline.
type Slopes<'a> = &'a dyn Fn(&Footprint) -> Vec<f64>;

/// An outline, the slope over each of its edges, their skeleton, and what the slopes are cut off at.
type Built = (Footprint, Vec<f64>, cadcraft_geom::Skeleton, Option<Box<Cut>>);

/// The outline that the slopes over `fp`, a part beside a higher storey, are made over.
fn beside_storey(slopes: Slopes<'_>, overhang: f64, fp: &Footprint) -> Result<(Footprint, Vec<f64>, Option<Box<Cut>>), RoofError> {
    let by = vec![overhang; fp.edges.len()];
    let laid = roof_cut::moved(fp, &by).zip(roof_cut::widened(fp, &by));
    let (real, wide) = laid.ok_or(RoofError::BadFootprint)?;
    let made_over = roof_cut::apart(wide.fp.clone())?;
    let own = slopes(&real.fp);
    if made_over == real.fp {
        return Ok((made_over, own, None));
    }
    let slope =
        |k: usize| real.from.iter().zip(&real.fp.edges).zip(&own).find(|((f, e), _)| **f == k && !e.against).map_or(f64::INFINITY, |(_, s)| *s);
    let over = wide.fp.edges.iter().zip(&wide.from).map(|(e, k)| if e.against { f64::INFINITY } else { slope(*k) }).collect();
    Ok((made_over, over, Some(Box::new(Cut { real, slopes: own, wide }))))
}

/// The overhung outline of `fp`, its slopes and its skeleton.
fn skeleton_of(slopes: Slopes<'_>, roof: &Roof, fp: &Footprint) -> Result<Built, RoofError> {
    let overhang = roof.overhang.max(0.0);
    let (fp, slopes, cut) = if fp.meets_storey() {
        beside_storey(slopes, overhang, fp)?
    } else {
        let fp = outset_footprint(fp, overhang)?;
        let slopes = slopes(&fp);
        (fp, slopes, None)
    };

    // If every edge is a gable end (infinite slope) there are no roof planes.
    if slopes.iter().all(|s| s.is_infinite()) {
        return Err(RoofError::Degenerate);
    }

    // roof_skeleton divides by slope to get weight; a 0.0 slope gives infinite weight
    // which the skeleton cannot handle. Use a tiny slope instead, then restore 0.0.
    let skel_slopes: Vec<f64> = slopes.iter().map(|s| if *s == 0.0 { 1e-6 } else { *s }).collect();

    // No plane rises from the storeys that stand in the outline.
    let mut all = vec![skel_slopes];
    all.extend(fp.holes.iter().map(|h| vec![f64::INFINITY; h.len()]));
    let skel = match cadcraft_geom::roof_skeleton(&fp.outer, &fp.holes, &all) {
        Ok(skel) => skel,
        Err(_) => return Err(RoofError::Skeleton),
    };

    if !cadcraft_geom::check(&skel, 1e-9).is_empty() {
        return Err(RoofError::Skeleton);
    }

    Ok((fp, slopes, skel, cut))
}

/// Build the roof geometry for `level` from `model` and the seed `roof`.
///
/// A positive `roof.overhang` outsets the outer footprint before building the
/// skeleton, so the planes cover the eave line plus the overhang; each plane is
/// still attributed to the wall it sits over.
///
/// Returns [`RoofError::NoWalls`] when there are no exterior walls on the level,
/// [`RoofError::BadFootprint`] when the footprint cannot be built,
/// [`RoofError::Skeleton`] when the skeleton fails its build or invariant checks, and
/// [`RoofError::Degenerate`] when a node is non-finite.
pub fn roof_geometry(model: &ArchModel, level: u32, roof: &Roof) -> Result<RoofGeom, RoofError> {
    if !roof.pitch_rise.is_finite() || !roof.pitch_run.is_finite() || !roof.overhang.is_finite() || !roof.thickness.is_finite() {
        return Err(RoofError::Degenerate);
    }
    let fp = match open_parts(model, level, roof, footprints_of(model, level, true))?.into_iter().next() {
        Some(fp) => fp,
        None => {
            if !model.walls.iter().any(|w| w.exterior && is_eave_wall(model, w, level)) {
                return Err(RoofError::NoWalls);
            }
            return Err(RoofError::BadFootprint);
        }
    };
    geometry_over(model, level, roof, fp)
}

/// [`roof_geometry`] over one building's footprint.
fn geometry_over(model: &ArchModel, level: u32, roof: &Roof, fp: Footprint) -> Result<RoofGeom, RoofError> {
    geometry_with(model, level, roof, fp, &|fp| wall_slopes(model, level, fp, roof))
}

/// [`geometry_over`] with the slope over each edge given by `slopes` (infinite for a gable).
pub(crate) fn geometry_with(model: &ArchModel, level: u32, roof: &Roof, fp: Footprint, slopes: Slopes<'_>) -> Result<RoofGeom, RoofError> {
    // Points clicked on screen carry noise far below a micron, which leaves walls that should be
    // in line or parallel a hair off: the skeleton of such an outline can fail its checks. The
    // outline is then taken on a grid too fine to see.
    let mut attempt = skeleton_of(slopes, roof, &fp);
    for grid in SNAP_GRIDS {
        if !matches!(attempt, Err(RoofError::Skeleton)) {
            break;
        }
        attempt = skeleton_of(slopes, roof, &snapped(&fp, grid));
    }
    if matches!(attempt, Err(RoofError::Skeleton)) {
        attempt = skeleton_of(slopes, roof, &crate::roof_storeys::straightened(&fp, &[]).0);
    }
    let (fp, slopes, skel, cut) = attempt?;

    for node in &skel.nodes {
        if !node.pos.is_finite() || !node.time.is_finite() {
            return Err(RoofError::Degenerate);
        }
    }

    let eave_z = eave_heights(model, level, &fp);
    Ok(RoofGeom { skel, fp, slopes, eave_z, cut })
}

/// The height of the eave over each edge of `fp`: the top of its wall.
fn eave_heights(model: &ArchModel, level: u32, fp: &Footprint) -> Vec<f64> {
    let elevation = model.levels.iter().find(|l| l.index == level).map(|l| l.elevation).unwrap_or(0.0);
    fp.edges.iter().map(|e| elevation + model.wall(e.wall).map(|w| w.height).unwrap_or(2.7)).collect()
}

/// The slopes over one building's outline `fp` and the geometry they come from, cut off at the roof's own outline.
pub(crate) fn slopes_over(
    model: &ArchModel,
    level: u32,
    roof: &Roof,
    fp: Footprint,
    slopes: Slopes<'_>,
) -> Result<(RoofGeom, Vec<RoofPlane>), RoofError> {
    let mut geom = geometry_with(model, level, roof, fp, slopes)?;
    let planes = planes_over(&geom, roof)?;
    let Some(cut) = geom.cut.take() else {
        return Ok((geom, planes.into_iter().map(|(_, p)| p).collect()));
    };
    let made = roof_cut::trimmed(roof_cut::pieces(planes, &cut.wide, &cut.real), &cut.real.fp)?;
    let planes = made.into_iter().map(|p| p.plane).collect();
    let eave_z = eave_heights(model, level, &cut.real.fp);
    Ok((RoofGeom { fp: cut.real.fp, slopes: cut.slopes, eave_z, ..geom }, planes))
}

/// The roof planes over one building, each with the number of the edge it rises from.
pub(crate) fn planes_over(geom: &RoofGeom, roof: &Roof) -> Result<Vec<(usize, RoofPlane)>, RoofError> {
    let skel = &geom.skel;
    let fp = &geom.fp;
    let slopes = &geom.slopes;
    let eave_z = &geom.eave_z;

    let mut planes = Vec::with_capacity(skel.faces.len());
    for face in &skel.faces {
        // The others are the storeys that stand in the outline.
        if face.ring != 0 {
            continue;
        }
        // Face `f` uses ring edge `f.edge` of ring `f.ring`; the footprint ring is already
        // cleaned of straight-through vertices, so this indexes `fp.edges`/`slopes` directly.
        let ring_points: Vec<Vec2> = face.nodes.iter().map(|&i| skel.nodes[i].pos).collect();
        for p in &ring_points {
            if !p.is_finite() {
                return Err(RoofError::Degenerate);
            }
        }
        // Drop consecutive duplicates and a trailing point equal to the first.
        let mut ring: Vec<Vec2> = Vec::with_capacity(ring_points.len());
        for &p in &ring_points {
            if ring.is_empty() || !ring.last().map_or(true, |q| q.near(p, 1e-9)) {
                ring.push(p);
            }
        }
        if ring.len() > 1 && ring.last().map_or(false, |q| q.near(ring[0], 1e-9)) {
            ring.pop();
        }
        let ring = crate::poly::ensure_ccw(&ring);

        let projected_area = crate::poly::ring_area(&ring).abs();
        if projected_area < 1e-9 {
            // A gable end (weight 0) sweeps a zero-area face; it is not a roof plane.
            continue;
        }
        if slopes[face.edge].is_infinite() {
            // A gable end (infinite slope) is a vertical face; it is not a roof plane.
            continue;
        }

        let edge = &fp.edges[face.edge];
        let plane = RoofPlane {
            ring,
            slope: slopes[face.edge],
            projected_area,
            eave_wall: Some(edge.wall),
            base_edge: [edge.a.x, edge.a.y, edge.b.x, edge.b.y],
            thickness: roof.thickness,
            overhang: roof.overhang.max(0.0),
            eave_z: eave_z[face.edge],
            ..Default::default()
        };
        planes.push((face.edge, plane));
    }

    Ok(planes)
}

/// Build a complete [`Roof`] for `level` from `model` and the seed `roof`: the planes over its
/// largest building, then those over the buildings detached from it.
///
/// Never returns a partial roof: on any failure it returns the corresponding
/// [`RoofError`] and the caller keeps the previous roof. The plane `edges` are left
/// empty (a later segment classifies them).
pub fn build_roof(model: &ArchModel, level: u32, roof: &Roof) -> Result<Roof, RoofError> {
    fit_roof(model, level, roof).map(|(roof, _)| roof)
}

/// [`build_roof`], and what the roof had to give up beside a higher storey.
///
/// Each building has the roof over its walls, whatever stands on them. Only where that goes into the rooms of a higher
/// storey, or there is none, is one made that ends at the storey.
pub fn fit_roof(model: &ArchModel, level: u32, roof: &Roof) -> Result<(Roof, Option<Fit>), RoofError> {
    let made = over_walls(model, level, roof);
    let (parts, fit) = crate::roof_storeys::beside_storeys(model, level, roof, made)?;
    joined(roof, level, parts).map(|made| (made, fit))
}

/// Why the style of `roof` cannot go over the walls of `level` as they are, whatever stands on them.
pub fn style_refusal(model: &ArchModel, level: u32, roof: &Roof) -> Option<RoofError> {
    over_walls(model, level, roof).err().filter(RoofError::is_shape)
}

/// The roof over each building of a level: its outline, and its planes and edges when it can have any.
pub(crate) type Roofed = Vec<(Footprint, Option<Shaped>)>;

/// The roofs over the walls of `level` alone, the largest building first.
pub(crate) fn over_walls(model: &ArchModel, level: u32, roof: &Roof) -> Result<Roofed, RoofError> {
    // A roof parameter that is not a finite number would leak a non-finite plane into
    // the model, so reject it up front.
    if !roof.pitch_rise.is_finite() || !roof.pitch_run.is_finite() || !roof.overhang.is_finite() || !roof.thickness.is_finite() {
        return Err(RoofError::Degenerate);
    }
    let mut buildings = footprints_of(model, level, true).into_iter();
    let main = buildings.next().ok_or_else(|| no_outline(model, level))?;
    let (planes, edges) = building_roof(model, level, roof, main.clone())?;
    if planes.is_empty() {
        return Err(RoofError::Degenerate);
    }
    if planes.len() > cadcraft_doc::MAX_ROOF_PLANES || (shaped(&planes, roof) && edges.len() > cadcraft_doc::arch::MAX_ROOF_EDGES) {
        return Err(RoofError::TooComplex);
    }
    // Detached buildings on the level, each under its own planes. One that cannot be roofed is left open rather than
    // costing the main house its roof.
    let others = buildings.map(|fp| (fp.clone(), building_roof(model, level, roof, fp).ok()));
    Ok(std::iter::once((main, Some((planes, edges)))).chain(others).collect())
}

/// The roofs of `parts` as one. A building that would take it past its limit is left open.
fn joined(roof: &Roof, level: u32, parts: Vec<Shaped>) -> Result<Roof, RoofError> {
    let mut parts = parts.into_iter();
    let (mut planes, mut edges) = parts.next().ok_or(RoofError::Degenerate)?;
    if planes.len() > cadcraft_doc::MAX_ROOF_PLANES {
        return Err(RoofError::TooComplex);
    }
    for (more, more_edges) in parts {
        if planes.len() + more.len() > cadcraft_doc::MAX_ROOF_PLANES {
            continue;
        }
        planes.extend(more);
        edges.extend(more_edges);
    }
    Ok(Roof {
        id: roof.id,
        level,
        pitch_rise: roof.pitch_rise,
        pitch_run: roof.pitch_run,
        overhang: roof.overhang,
        thickness: roof.thickness,
        fascia: roof.fascia,
        soffit: roof.soffit,
        manual: roof.manual,
        hand_edited: roof.hand_edited,
        planes,
        edges,
        shape: roof.shape.clone(),
        trim: roof.trim,
        framing: roof.framing.clone(),
        ..Roof::default()
    })
}

/// Why a level has no outline for a roof.
fn no_outline(model: &ArchModel, level: u32) -> RoofError {
    if model.walls.iter().any(|w| w.exterior && is_eave_wall(model, w, level)) { RoofError::BadFootprint } else { RoofError::NoWalls }
}

/// Whether the style or a directive took `planes` past the plain roof.
fn shaped(planes: &[RoofPlane], roof: &Roof) -> bool {
    !roof.shape.is_plain() || planes.iter().any(|p| p.part != Default::default())
}

/// The planes and edges over one building, or over one part of it beside a higher storey.
pub(crate) fn building_roof(model: &ArchModel, level: u32, roof: &Roof, fp: Footprint) -> Result<crate::roof_shape::Shaped, RoofError> {
    if crate::roof_shape::is_shaped(model, roof, &fp) {
        return crate::roof_shape::build(model, level, roof, &fp);
    }
    let (geom, planes) = slopes_over(model, level, roof, fp, &|fp| wall_slopes(model, level, fp, roof))?;
    let edges = if geom.fp.meets_storey() { crate::roof_shape::plane_edges(&geom.fp, &planes) } else { crate::roofedge::roof_edges_geom(&geom) };
    Ok((planes, edges))
}

/// [`build_roof`], or the plain roof of the walls when only the style, or the walls' own overhangs and
/// eave heights, do not fit the building. The style stays with the roof, so it comes back when the building allows it again.
pub fn build_roof_or_plain(model: &ArchModel, level: u32, roof: &Roof) -> Result<Roof, RoofError> {
    fit_roof_or_plain(model, level, roof).map(|(roof, _)| roof)
}

/// [`build_roof_or_plain`], and what the roof had to give up beside a higher storey.
pub fn fit_roof_or_plain(model: &ArchModel, level: u32, roof: &Roof) -> Result<(Roof, Option<Fit>), RoofError> {
    let made = over_walls_or_plain(model, level, roof);
    let simple = Roof { shape: Default::default(), ..roof.clone() };
    let bare = crate::roof_eaves::without_own(model);
    let mut why = RoofError::Skeleton;
    for (model, wish) in [(model, roof), (model, &simple), (&bare, &simple)] {
        match crate::roof_storeys::beside_storeys(model, level, wish, made.clone()) {
            Err(e) if e.is_shape() => why = e,
            Ok((parts, fit)) => return joined(roof, level, parts).map(|made| (made, fit)),
            Err(e) => return Err(e),
        }
    }
    Err(why)
}

fn over_walls_or_plain(model: &ArchModel, level: u32, roof: &Roof) -> Result<Roofed, RoofError> {
    match over_walls(model, level, roof) {
        Err(e) if e.is_shape() => {
            let simple = Roof { shape: Default::default(), ..roof.clone() };
            match over_walls(model, level, &simple) {
                Err(e) if e.is_shape() => over_walls(&crate::roof_eaves::without_own(model), level, &simple),
                other => other,
            }
        }
        other => other,
    }
}

/// The apex elevation of a single roof plane: the eave elevation plus the rise to the
/// ridge. The ring's base edge is the overhang outline, so the run is reduced by the
/// overhang before multiplying by the slope (the eave — where `eave_z` applies — lies
/// `overhang` inside from the outline). Returns 0.0 for an empty ring or a
/// zero-length base edge.
pub fn plane_apex_z(plane: &RoofPlane) -> f64 {
    if plane.ring.is_empty() {
        return 0.0;
    }
    let a = Vec2::new(plane.base_edge[0], plane.base_edge[1]);
    let b = Vec2::new(plane.base_edge[2], plane.base_edge[3]);
    let ab = b - a;
    if ab.len() < 1e-12 {
        return 0.0;
    }
    if plane.profile.is_some() {
        return plane.ring.iter().filter_map(|p| crate::ceiling::underside_z_of(plane, *p)).fold(0.0, f64::max);
    }
    let run = plane.ring.iter().map(|p| (ab.cross(*p - a)).abs() / ab.len()).fold(0.0, f64::max);
    plane.eave_z + (run - plane.overhang) * plane.slope
}

/// The apex elevation of a whole roof: the maximum over its planes, or 0.0 when it
/// has none.
pub fn roof_apex_z(roof: &Roof) -> f64 {
    roof.planes.iter().map(plane_apex_z).fold(0.0, f64::max)
}

/// Sum of the finite projected areas of a roof's planes.
pub fn projected_area_sum(roof: &Roof) -> f64 {
    roof.planes.iter().filter(|p| p.projected_area.is_finite()).map(|p| p.projected_area).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_house_drawn_by_mouse_is_roofed() {
        // A 42 x 39 m house with four curved bays; each corner is a fraction of a micron off, as
        // clicked points are.
        let ring = [
            (1.15, 7.3),
            (3.25, 7.3),
            (7.1, 7.3),
            (13.05, 7.3),
            (13.05, 7.7),
            (14.75, 7.7),
            (14.75, 6.6),
            (18.15, 6.6),
            (18.15, 7.7),
            (19.9, 7.7),
            (19.9, 7.3),
            (24.55, 7.3),
            (24.55, 9.55),
            (25.35, 9.55),
            (25.35, 11.5),
            (24.55, 11.5),
            (24.55, 17.0),
            (25.45, 18.05),
            (41.85, 18.05),
            (41.85, 44.45),
            (38.5, 44.45),
            (38.5, 45.35),
            (36.6, 45.35),
            (36.6, 44.45),
            (28.75, 44.45),
            (28.75, 39.75),
            (24.9, 39.75),
            (24.9, 29.75),
            (23.85, 28.75),
            (21.25, 23.5),
            (19.8, 22.1),
            (18.6, 22.1),
            (14.4, 22.1),
            (9.65, 22.1),
            (9.65, 26.15),
            (8.95, 26.15),
            (8.95, 28.5),
            (7.3, 28.5),
            (2.55, 28.5),
            (1.05, 28.5),
            (1.05, 22.2),
            (0.0, 22.2),
            (0.0, 11.75),
            (1.15, 11.75),
        ];
        let bays = [(1, 5.175, 4.9998), (28, 20.4359, 27.172), (31, 16.5, 24.2), (37, 4.925, 31.1501)];
        for seed in 0..6u32 {
            let noise = |i: usize, k: f64| 3e-7 * ((i as f64 + 1.0) * k + f64::from(seed)).sin();
            let at = |i: usize| {
                let i = i % ring.len();
                Vec2::new(ring[i].0 + noise(i, 12.9), ring[i].1 + noise(i, 78.2))
            };
            let mut m = ArchModel::default();
            for i in 0..ring.len() {
                let mut w = Wall::new(at(i), at(i + 1), 0.3);
                if let Some((_, x, y)) = bays.iter().find(|b| b.0 == i) {
                    let arc = cadcraft_doc::arch::curve::OvalArc::through(w.start, Vec2::new(*x, *y), w.end).expect("an arc");
                    assert!(w.set_arc(&arc));
                }
                m.push_wall(w);
            }
            let roof = build_roof(&m, 0, &test_roof()).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
            let covered: f64 = roof.planes.iter().map(|p| p.projected_area).sum();
            assert!((850.0..1000.0).contains(&covered), "seed {seed}: {covered}");
        }
    }

    #[test]
    fn an_inside_wall_on_a_jogged_corner_leaves_the_roof_whole() {
        // The south wall steps in by 0.4 m, and an inside wall runs on in line with the step.
        let v = Vec2::new;
        let mut m = ArchModel::default();
        let ring = [v(0.0, 0.0), v(4.0, 0.0), v(4.0, 0.4), v(9.0, 0.4), v(9.0, 7.0), v(0.0, 7.0)];
        for i in 0..ring.len() {
            m.push_wall(Wall::new(ring[i], ring[(i + 1) % ring.len()], 0.3));
        }
        let before = outer_footprint(&m, 0).expect("a footprint");
        m.push_wall(Wall { exterior: false, ..Wall::new(v(4.0, 0.4), v(4.0, 7.0), 0.15) });
        assert_eq!(outer_footprint(&m, 0).as_ref(), Some(&before));
        assert_eq!(before.outer.len(), 6);
    }
    use cadcraft_doc::{ArchModel, Level};
    use cadcraft_geom::Vec2;

    fn fe(i: u32, a: (f64, f64), b: (f64, f64)) -> FootprintEdge {
        FootprintEdge::new(ArchId(i), Vec2::new(a.0, a.1), Vec2::new(b.0, b.1))
    }

    fn square_edges() -> Vec<FootprintEdge> {
        vec![fe(0, (0.0, 0.0), (4.0, 0.0)), fe(1, (4.0, 0.0), (4.0, 4.0)), fe(2, (4.0, 4.0), (0.0, 4.0)), fe(3, (0.0, 4.0), (0.0, 0.0))]
    }

    #[test]
    fn footprint_rejects_a_wall_crossing_the_building() {
        let mut model = ArchModel::default();
        // Square 0,0..8,8
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(8.0, 0.0), Vec2::new(8.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(8.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        // Crossing wall (4,-2)-(4,10)
        model.push_wall(Wall::new(Vec2::new(4.0, -2.0), Vec2::new(4.0, 10.0), 0.2));

        assert!(outer_footprint(&model, 0).is_none(), "footprint should reject crossing wall");
        assert!(build_roof(&model, 0, &test_roof()).is_err(), "roof build should fail");
    }

    #[test]
    fn footprint_accepts_a_wall_collinear_with_a_ring_edge() {
        let mut model = ArchModel::default();
        // Square 0,0..8,8
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(8.0, 0.0), Vec2::new(8.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(8.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        // Collinear extension (0,8)-(12,8)
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(12.0, 8.0), 0.2));

        assert!(outer_footprint(&model, 0).is_some(), "footprint should accept collinear wall");
        assert!(build_roof(&model, 0, &test_roof()).is_ok(), "roof build should succeed");
    }

    #[test]
    fn footprint_of_a_plain_house_is_unchanged() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 4);
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        assert!((projected_area_sum(&roof) - 83.64).abs() < 1e-6);
    }

    #[test]
    fn wall_inside_ring_skips_ring_walls_and_outside_walls() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = [ArchId(1)].into_iter().collect();

        // Wall in ring_walls
        let w_in = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        // Note: wall.id is not set by Wall::new, defaults to ArchId(0) or similar?
        // In tests, we usually set IDs or rely on push_wall assigning them.
        // Here we construct manually. Let's assume ArchId(1) for the ring wall.
        let mut w_in = w_in;
        w_in.id = ArchId(1);
        assert!(!wall_inside_ring(&w_in, &ring, &ring_walls), "ring wall should be skipped");

        // Wall outside
        let mut w_out = Wall::new(Vec2::new(20.0, 20.0), Vec2::new(30.0, 20.0), 0.2);
        w_out.id = ArchId(2);
        assert!(!wall_inside_ring(&w_out, &ring, &ring_walls), "outside wall should be skipped");

        // Wall inside
        let mut w_int = Wall::new(Vec2::new(5.0, 5.0), Vec2::new(6.0, 5.0), 0.2);
        w_int.id = ArchId(3);
        assert!(wall_inside_ring(&w_int, &ring, &ring_walls), "interior wall should be detected");
    }

    #[test]
    fn wall_inside_ring_with_nan_midpoint_is_false() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = std::collections::BTreeSet::new();

        // Wall with NaN endpoints → NaN midpoint → not inside.
        let mut w = Wall::new(Vec2::new(f64::NAN, f64::NAN), Vec2::new(f64::NAN, f64::NAN), 0.2);
        w.id = ArchId(99);
        assert!(!wall_inside_ring(&w, &ring, &ring_walls), "NaN midpoint must not be inside");
    }

    #[test]
    fn wall_inside_ring_at_exact_tolerance_is_not_inside() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = std::collections::BTreeSet::new();

        // Wall with midpoint exactly at distance thickness/2 + 1e-3 from the boundary.
        // thickness = 0.2 → threshold = 0.101. Place midpoint at x = 0.101 (distance 0.101 from left edge).
        let mut w = Wall::new(Vec2::new(0.101, 5.0), Vec2::new(0.101, 6.0), 0.2);
        w.id = ArchId(99);
        assert!(!wall_inside_ring(&w, &ring, &ring_walls), "wall at exact tolerance must not be inside (strict >)");
    }

    #[test]
    fn wall_inside_ring_just_inside_tolerance_is_inside() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = std::collections::BTreeSet::new();

        // Wall with midpoint just past the tolerance (0.101 + 1e-6).
        let mut w = Wall::new(Vec2::new(0.101 + 1e-6, 5.0), Vec2::new(0.101 + 1e-6, 6.0), 0.2);
        w.id = ArchId(99);
        assert!(wall_inside_ring(&w, &ring, &ring_walls), "wall just inside tolerance must be inside");
    }

    #[test]
    fn wall_inside_ring_just_outside_tolerance_is_not_inside() {
        let ring = vec![Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = std::collections::BTreeSet::new();

        // Wall with midpoint just under the tolerance (0.101 - 1e-6).
        let mut w = Wall::new(Vec2::new(0.101 - 1e-6, 5.0), Vec2::new(0.101 - 1e-6, 6.0), 0.2);
        w.id = ArchId(99);
        assert!(!wall_inside_ring(&w, &ring, &ring_walls), "wall just outside tolerance must not be inside");
    }

    #[test]
    fn footprint_rejects_multiple_crossing_walls() {
        let mut model = ArchModel::default();
        // Square 0,0..8,8
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(8.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(8.0, 0.0), Vec2::new(8.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(8.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        // Two crossing walls
        model.push_wall(Wall::new(Vec2::new(4.0, -2.0), Vec2::new(4.0, 10.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(-2.0, 4.0), Vec2::new(10.0, 4.0), 0.2));

        assert!(outer_footprint(&model, 0).is_none(), "footprint should reject multiple crossing walls");
        assert!(build_roof(&model, 0, &test_roof()).is_err(), "roof build should fail with multiple crossing walls");
    }

    #[test]
    fn footprint_rejects_crossing_wall_on_l_shape() {
        let mut model = ArchModel::default();
        // L-shaped building
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(6.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(6.0, 8.0), Vec2::new(6.0, 12.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(6.0, 12.0), Vec2::new(0.0, 12.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 12.0), Vec2::new(0.0, 0.0), 0.2));
        // Crossing wall through the L
        model.push_wall(Wall::new(Vec2::new(5.0, -2.0), Vec2::new(5.0, 14.0), 0.2));

        assert!(outer_footprint(&model, 0).is_none(), "footprint should reject crossing wall on L-shape");
        assert!(build_roof(&model, 0, &test_roof()).is_err(), "roof build should fail on L-shape with crossing wall");
    }

    #[test]
    fn wall_inside_ring_with_empty_ring_is_false() {
        let ring: Vec<Vec2> = Vec::new();
        let ring_walls: std::collections::BTreeSet<cadcraft_doc::ArchId> = std::collections::BTreeSet::new();

        let mut w = Wall::new(Vec2::new(5.0, 5.0), Vec2::new(6.0, 5.0), 0.2);
        w.id = ArchId(99);
        assert!(!wall_inside_ring(&w, &ring, &ring_walls), "wall must not be inside an empty ring");
    }

    #[test]
    fn vkey_quantises_to_microns() {
        assert_eq!(vkey(Vec2::new(1.0000004, 2.0), Vec2::ZERO), (1_000_000, 2_000_000));
        assert_eq!(vkey(Vec2::new(1.0000004 - 1e-7, 2.0), Vec2::ZERO), (1_000_000, 2_000_000));
    }

    #[test]
    fn walk_ring_orders_a_closed_ring() {
        let s = square_edges();
        let scrambled = vec![fe(2, (0.0, 4.0), (4.0, 4.0)), s[0].clone(), fe(3, (0.0, 0.0), (0.0, 4.0)), s[1].clone()];
        let origin = ring_origin(&scrambled);
        let ring = walk_ring(&scrambled, origin);
        let ring = ring.expect("closed ring");
        assert_eq!(ring.len(), 4);
        for i in 0..4 {
            assert!(ring[i].b.near(ring[(i + 1) % 4].a, 1e-6));
        }
        let pts: Vec<Vec2> = ring.iter().map(|e| e.a).collect();
        assert!(crate::poly::ring_area(&pts).abs() > 1.0);
    }

    #[test]
    fn walk_ring_prunes_a_dangling_stub() {
        let mut edges = square_edges();
        edges.push(fe(4, (4.0, 0.0), (6.0, 0.0)));
        let origin = ring_origin(&edges);
        prune_spurs(&mut edges, origin);
        assert_eq!(edges.len(), 4);
        assert!(walk_ring(&edges, origin).is_some());
    }

    #[test]
    fn walk_ring_rejects_disconnected_rings() {
        let mut edges = square_edges();
        for (i, e) in square_edges().into_iter().enumerate() {
            let sh = Vec2::new(10.0, 0.0);
            edges.push(FootprintEdge::new(ArchId(4 + i as u32), e.a + sh, e.b + sh));
        }
        let origin = ring_origin(&edges);
        let comps = components(&edges, origin);
        assert_eq!(comps.len(), 2);
        assert!(walk_ring(&edges, origin).is_none());
    }

    #[test]
    fn merge_straight_merges_collinear_runs() {
        let mut ring = vec![
            fe(0, (0.0, 0.0), (2.0, 0.0)),
            fe(0, (2.0, 0.0), (4.0, 0.0)),
            fe(1, (4.0, 0.0), (4.0, 4.0)),
            fe(2, (4.0, 4.0), (0.0, 4.0)),
            fe(3, (0.0, 4.0), (0.0, 0.0)),
        ];
        merge_straight(&mut ring, 0.0);
        assert_eq!(ring.len(), 4);
        assert!(ring[0].a.near(Vec2::new(0.0, 0.0), 1e-9));
        assert!(ring[0].b.near(Vec2::new(4.0, 0.0), 1e-9));
    }

    /// A 10 × 8 rectangular house, 0.2 m walls, level 0.
    fn rectangular_house(model: &mut ArchModel) {
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
    }

    fn ring_extents(fp: &Footprint) -> (f64, f64, f64, f64) {
        let xs: Vec<f64> = fp.outer.iter().map(|p| p.x).collect();
        let ys: Vec<f64> = fp.outer.iter().map(|p| p.y).collect();
        (
            xs.iter().cloned().fold(f64::INFINITY, f64::min),
            ys.iter().cloned().fold(f64::INFINITY, f64::min),
            xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
        )
    }

    #[test]
    fn footprint_of_the_phase1_house_is_10_2_by_8_2() {
        let mut model = ArchModel::default();
        rectangular_house(&mut model);
        let fp = outer_footprint(&model, 0).unwrap();
        assert_eq!(fp.outer.len(), 4);
        assert_eq!(fp.edges.len(), 4);
        let (min_x, min_y, max_x, max_y) = ring_extents(&fp);
        assert!((max_x - min_x - 10.2).abs() < 1e-6, "width {} != 10.2", max_x - min_x);
        assert!((max_y - min_y - 8.2).abs() < 1e-6, "height {} != 8.2", max_y - min_y);
        assert!(crate::poly::ring_area(&fp.outer) > 0.0, "ring must be CCW");
    }

    #[test]
    fn footprint_merges_collinear_edges() {
        let mut model = ArchModel::default();
        // Split the bottom wall into two collinear runs.
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        let fp = outer_footprint(&model, 0).unwrap();
        assert_eq!(fp.edges.len(), 4, "the two bottom runs must merge");
        let e = &fp.edges.iter().find(|e| (e.b.x - e.a.x).abs() > 5.0).unwrap();
        assert!((e.b.x - e.a.x - 10.2).abs() < 1e-6, "merged run length {} != 10.2", e.b.x - e.a.x);
    }

    #[test]
    fn footprint_rejects_self_crossing() {
        // A bowtie: two crossing diagonals plus two verticals produce a
        // non-simple outer-face ring.
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 20.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 20.0), 0.2));
        assert!(outer_footprint(&model, 0).is_none());

        // Fewer than 3 exterior walls is also rejected.
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        assert!(outer_footprint(&model, 0).is_none());
    }

    #[test]
    fn footprint_rejects_over_256_edges() {
        let mut model = ArchModel::default();
        // 257 walls around a circle → 257 edges > 256 cap.
        for i in 0..257 {
            let a = (i as f64) * (std::f64::consts::PI * 2.0 / 257.0);
            let b = ((i + 1) as f64) * (std::f64::consts::PI * 2.0 / 257.0);
            model.push_wall(Wall::new(Vec2::new(10.0 * a.cos(), 10.0 * a.sin()), Vec2::new(10.0 * b.cos(), 10.0 * b.sin()), 0.2));
        }
        assert!(outer_footprint(&model, 0).is_none());
    }

    #[test]
    fn gable_directive_gives_infinite_slope() {
        let mut model = ArchModel::default();
        rectangular_house(&mut model);
        let roof = Roof::default();
        // Set the right wall (id 1) to Gable.
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(1)) {
            w.roof_directive = RoofDirective::Gable;
        }
        let fp = outer_footprint(&model, 0).unwrap();
        let slopes = wall_slopes(&model, 0, &fp, &roof);
        assert_eq!(slopes.len(), 4);
        assert!(slopes.iter().any(|s| s.is_infinite() && *s > 0.0), "expected an INFINITY slope for the gable wall");
        let default = roof.slope();
        assert!(slopes.iter().all(|s| *s == default || s.is_infinite()), "non-gable slopes must equal the roof default");
    }

    #[test]
    fn top_level_picks_the_highest_level_with_walls() {
        let mut model = ArchModel::default();
        // A wall on level 0 and a wall on level 2.
        let w0 = model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        let w2 = model.push_wall(Wall::new(Vec2::new(0.0, 10.0), Vec2::new(10.0, 10.0), 0.2));
        // Move the second wall to level 2.
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == w2) {
            w.base_level = 2;
        }
        // Ensure a level 2 exists.
        if model.level(2).is_none() {
            model.levels.push(Level { index: 2, name: "Level 3".into(), elevation: 2.7, ..Level::default() });
        }
        assert_eq!(top_level(&model), 2);

        // No exterior walls → last level (0).
        let empty = ArchModel::default();
        assert_eq!(top_level(&empty), 0);
    }

    #[test]
    fn top_level_picks_the_highest_level_by_elevation() {
        let mut add_ring = |model: &mut ArchModel, level: u32| {
            let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let mut wall = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
                wall.exterior = true;
                wall.base_level = level;
                model.push_wall(wall);
            }
        };

        let mut model = ArchModel::default();
        model.levels.clear();
        model.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ..Level::default() });
        model.levels.push(Level { index: 1, name: "Basement".into(), elevation: -2.7, ..Level::default() });
        add_ring(&mut model, 0);
        add_ring(&mut model, 1);
        assert_eq!(top_level(&model), 0);

        let mut model = ArchModel::default();
        model.levels.clear();
        model.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ..Level::default() });
        model.levels.push(Level { index: 1, name: "Main".into(), elevation: 2.7, ..Level::default() });
        add_ring(&mut model, 0);
        add_ring(&mut model, 1);
        assert_eq!(top_level(&model), 1);

        let mut model = ArchModel::default();
        model.levels.clear();
        model.levels.push(Level { index: 0, name: "Lower".into(), elevation: 0.0, ..Level::default() });
        model.levels.push(Level { index: 1, name: "Main".into(), elevation: 2.7, ..Level::default() });
        let mut wall = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        wall.exterior = true;
        wall.base_level = 0;
        wall.top_level = Some(1);
        model.push_wall(wall);
        assert_eq!(top_level(&model), 1);
    }

    /// A fixture roof: no overhang, no thickness, default 6/12 pitch.
    /// A closed ring of outside walls round (x0, y0)-(x1, y1).
    fn house_at(m: &mut ArchModel, x0: f64, y0: f64, x1: f64, y1: f64) {
        let c = [Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)];
        for i in 0..4 {
            m.push_wall(Wall { start: c[i], end: c[(i + 1) % 4], thickness: 0.2, height: 2.7, exterior: true, ..Default::default() });
        }
    }

    #[test]
    fn detached_buildings_get_a_roof_each() {
        let mut m = ArchModel::default();
        house_at(&mut m, 0.0, 0.0, 12.0, 8.0);
        let alone = build_roof(&m, 0, &test_roof()).unwrap();
        house_at(&mut m, 20.0, 0.0, 26.0, 6.0); // a garage
        house_at(&mut m, 40.0, 0.0, 41.0, 1.0); // a planter
        house_at(&mut m, 5.0, 3.0, 8.0, 5.5); // rooms built as outside walls: a courtyard
        let level = outer_footprints(&m, 0);
        // The ring inside the house runs through it, so the house keeps the rule it had.
        assert!(level.is_empty() || level.len() == 2, "{}", level.len());
        m.walls.truncate(12);
        assert_eq!(outer_footprints(&m, 0).len(), 2);
        let both = build_roof(&m, 0, &test_roof()).unwrap();
        assert_eq!(both.planes.len(), alone.planes.len() + 4);
        assert_eq!(both.planes[..alone.planes.len()], alone.planes[..], "the house keeps its roof");
        let over = |x: f64, y: f64| both.planes.iter().any(|p| ring_contains(&p.ring, Vec2::new(x, y)));
        assert!(over(23.0, 2.9) && !over(16.0, 3.0) && !over(40.5, 0.4));
        // A wall of the garage finds its own eave edge.
        let garage = m.walls[4].id;
        assert!(level_footprint(&m, 0).unwrap().edges.iter().any(|e| e.wall == garage));
        assert!(outer_footprint(&m, 0).unwrap().edges.iter().all(|e| e.wall != garage));
    }

    fn test_roof() -> Roof {
        Roof { overhang: 0.0, thickness: 0.0, ..Roof::default() }
    }

    /// A 10 × 8 rectangular house, 0.2 m walls, all 2.4 m high, level 0.
    fn house_10_8(model: &mut ArchModel) {
        rectangular_house(model);
        for w in model.walls.iter_mut() {
            w.height = 2.4;
        }
    }

    fn closed_ring_walls(model: &mut ArchModel, pts: &[(f64, f64)]) {
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
            w.height = 2.4;
            model.push_wall(w);
        }
    }

    fn assert_closed_simple(fp: &Footprint) {
        assert!(crate::poly::is_simple(&fp.outer));
        let n = fp.edges.len();
        assert_eq!(n, fp.outer.len());
        for i in 0..n {
            assert!(fp.edges[i].b.near(fp.edges[(i + 1) % n].a, 1e-6), "edge {i} does not meet the next");
        }
    }

    #[test]
    fn t_footprint_is_a_closed_simple_ring() {
        let mut model = ArchModel::default();
        closed_ring_walls(&mut model, &[(0.0, 0.0), (12.0, 0.0), (12.0, 4.0), (8.0, 4.0), (8.0, 8.0), (4.0, 8.0), (4.0, 4.0), (0.0, 4.0)]);
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 8);
        assert_closed_simple(&fp);
    }

    #[test]
    fn l_footprint_is_a_closed_simple_ring() {
        let mut model = ArchModel::default();
        closed_ring_walls(&mut model, &[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (6.0, 8.0), (6.0, 12.0), (0.0, 12.0)]);
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 6);
        assert_closed_simple(&fp);
    }

    #[test]
    fn footprint_rejects_disconnected_walls() {
        let mut model = ArchModel::default();
        closed_ring_walls(&mut model, &[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)]);
        closed_ring_walls(&mut model, &[(20.0, 0.0), (24.0, 0.0), (24.0, 4.0), (20.0, 4.0)]);
        let fp = outer_footprint(&model, 0).expect("one building's ring");
        assert_eq!(fp.outer.len(), 4);
    }

    #[test]
    fn rectangle_footprint_is_the_outer_face_ring() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 4);
        let min_x = fp.outer.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max_x = fp.outer.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        let min_y = fp.outer.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let max_y = fp.outer.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x + 0.1).abs() < 1e-6 && (max_x - 10.1).abs() < 1e-6);
        assert!((min_y + 0.1).abs() < 1e-6 && (max_y - 8.1).abs() < 1e-6);
        assert!(crate::poly::ring_area(&fp.outer) > 0.0);
        assert_closed_simple(&fp);
    }

    #[test]
    fn footprint_prunes_a_dangling_exterior_stub() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let mut stub = Wall::new(Vec2::new(10.0, 0.0), Vec2::new(12.0, 0.0), 0.2);
        stub.height = 2.4;
        model.push_wall(stub);
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 4);
    }

    #[test]
    fn hip_roof_has_four_planes() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        assert_eq!(roof.planes.len(), 4, "a hip roof over a rectangle should have 4 planes");
    }

    #[test]
    fn hip_ridge_is_at_the_expected_height() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        // 2.4 + 4.1 * 0.5 = 4.45
        assert!((roof_apex_z(&roof) - 4.45).abs() < 1e-6, "roof_apex_z {} != 4.45", roof_apex_z(&roof));
        // The ridge nodes sit at y ≈ 4.0 and span x from 4.0 to 6.0.
        let geom = roof_geometry(&model, 0, &test_roof()).unwrap();
        let ridge_nodes: Vec<&cadcraft_geom::SkeletonNode> = geom.skel.nodes.iter().filter(|n| (n.pos.y - 4.0).abs() < 1e-6).collect();
        assert!(!ridge_nodes.is_empty(), "no ridge nodes found");
        let min_x = ridge_nodes.iter().map(|n| n.pos.x).fold(f64::INFINITY, f64::min);
        let max_x = ridge_nodes.iter().map(|n| n.pos.x).fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x - 4.0).abs() < 1e-6, "ridge min_x {} != 4.0", min_x);
        assert!((max_x - 6.0).abs() < 1e-6, "ridge max_x {} != 6.0", max_x);
    }

    #[test]
    fn ridge_height_tracks_pitch() {
        let pitches = [(4.0, 12.0, 3.766667), (6.0, 12.0, 4.45), (12.0, 12.0, 6.5)];
        for (rise, run, expected) in pitches {
            let mut model = ArchModel::default();
            house_10_8(&mut model);
            let roof = Roof { pitch_rise: rise, pitch_run: run, overhang: 0.0, thickness: 0.0, ..Roof::default() };
            let built = build_roof(&model, 0, &roof).unwrap();
            let apex = roof_apex_z(&built);
            assert!((apex - expected).abs() < 1e-6, "pitch {rise}/{run}: apex {} != {}", apex, expected);
        }
    }

    #[test]
    fn square_gives_a_pyramid() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(4.0, 4.0), Vec2::new(0.0, 4.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, 0.0), 0.2));
        for w in model.walls.iter_mut() {
            w.height = 2.4;
        }
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        assert_eq!(roof.planes.len(), 4, "a 4x4 square hip roof should have 4 triangular planes");
        // All four planes meet at the centre (2.0, 2.0).
        for plane in &roof.planes {
            assert!(
                plane.ring.iter().any(|p| (p.x - 2.0).abs() < 1e-6 && (p.y - 2.0).abs() < 1e-6),
                "a plane ring should meet at the centre: {:?}",
                plane.ring
            );
        }
    }

    #[test]
    fn two_gables_give_two_planes() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        // Left wall (x=0, wall 3) and right wall (x=10, wall 1) become gable ends.
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(1)) {
            w.roof_directive = RoofDirective::Gable;
        }
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(3)) {
            w.roof_directive = RoofDirective::Gable;
        }
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        assert_eq!(roof.planes.len(), 2, "two gable ends should give 2 planes");
        // The two planes' base edges span x from -0.1 to 10.1.
        let min_x = roof.planes.iter().flat_map(|p| [p.base_edge[0], p.base_edge[2]]).fold(f64::INFINITY, f64::min);
        let max_x = roof.planes.iter().flat_map(|p| [p.base_edge[0], p.base_edge[2]]).fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x - (-0.1)).abs() < 1e-6, "base edge min_x {} != -0.1", min_x);
        assert!((max_x - 10.1).abs() < 1e-6, "base edge max_x {} != 10.1", max_x);
    }

    #[test]
    fn gable_plus_hip_gives_three_planes() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        // Only the right wall (x=10, wall 1) is a gable end.
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(1)) {
            w.roof_directive = RoofDirective::Gable;
        }
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        assert_eq!(roof.planes.len(), 3, "one gable end should give 3 planes");
    }

    #[test]
    fn every_plane_slope_equals_its_pitch() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        for plane in &roof.planes {
            let Some(wall) = plane.eave_wall.as_ref().and_then(|id| model.wall(*id)) else {
                continue;
            };
            let pitch = wall.roof_pitch.unwrap_or(roof.pitch_rise);
            let run = roof.pitch_run;
            let expected = if pitch.is_finite() && run.is_finite() && run > 0.0 { pitch / run } else { roof.pitch_rise / roof.pitch_run };
            assert!((plane.slope - expected).abs() < 1e-12, "plane slope {} != pitch {} for wall {:?}", plane.slope, expected, wall.id);
        }
    }

    #[test]
    fn projected_areas_sum_to_the_footprint() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        let sum = projected_area_sum(&roof);
        assert!((sum - 83.64).abs() < 1e-6, "projected area sum {} != 83.64 (10.2 x 8.2)", sum);
    }

    #[test]
    fn overhang_projected_area_is_103_04() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        assert!(
            (projected_area_sum(&roof) - 103.04).abs() < 1e-6,
            "overhang projected area sum {} != 103.04 (11.2 x 9.2)",
            projected_area_sum(&roof),
        );
    }

    #[test]
    fn overhang_grows_the_footprint_not_the_apex() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let no_oh = build_roof(&model, 0, &Roof { overhang: 0.0, thickness: 0.0, ..Roof::default() }).unwrap();
        let oh = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        // Overhang grows the eaves but not the plane count.
        assert_eq!(no_oh.planes.len(), oh.planes.len(), "overhang must not change the plane count");
        assert_eq!(no_oh.planes.len(), 4, "hip roof should keep 4 planes with overhang");
        // The apex lies inside the wall line; the overhang only grows the eaves.
        assert!((roof_apex_z(&no_oh) - 4.45).abs() < 1e-6, "no-overhang apex {} != 4.45", roof_apex_z(&no_oh));
        assert!((roof_apex_z(&oh) - 4.45).abs() < 1e-6, "overhang apex {} != 4.45", roof_apex_z(&oh));
        assert!(
            projected_area_sum(&oh) > projected_area_sum(&no_oh),
            "overhang must grow the footprint: {} <= {}",
            projected_area_sum(&oh),
            projected_area_sum(&no_oh),
        );
    }

    #[test]
    fn outset_edges_are_attributed_to_the_nearest_wall() {
        let mut model = ArchModel::default();
        rectangular_house(&mut model);
        let fp = outer_footprint(&model, 0).unwrap();
        let outset = outset_footprint(&fp, 0.5).unwrap();
        assert_eq!(outset.outer.len(), outset.edges.len(), "each outset edge must be a point pair");
        assert_eq!(outset.edges.len(), fp.edges.len(), "a rectangular outset must keep one edge per wall");
        // Every attribute is a real wall on the level.
        for e in &outset.edges {
            assert!(model.wall(e.wall).is_some(), "outset edge attributed to an unknown wall {:?}", e.wall);
        }
        // The outset ring preserves order; each side is nearest to its own footprint side,
        // so per-index the attribution equals the footprint's (the "nearest" rule).
        for (i, e) in outset.edges.iter().enumerate() {
            assert_eq!(e.wall, fp.edges[i].wall, "outset edge {i} attributed to wall {:?}, expected {:?} (nearest rule)", e.wall, fp.edges[i].wall,);
        }
    }

    #[test]
    fn zero_overhang_is_unchanged() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let fp = outer_footprint(&model, 0).unwrap();
        assert_eq!(outset_footprint(&fp, 0.0).unwrap(), fp, "zero overhang must return the footprint unchanged");
        let no_oh = build_roof(&model, 0, &Roof { overhang: 0.0, thickness: 0.0, ..Roof::default() }).unwrap();
        assert!(
            (projected_area_sum(&no_oh) - 83.64).abs() < 1e-6,
            "zero-overhang projected area sum {} != 83.64 (10.2 x 8.2)",
            projected_area_sum(&no_oh),
        );
    }

    #[test]
    fn bad_footprint_returns_err_not_a_partial_roof() {
        // No exterior walls on the level → NoWalls, no roof.
        let mut model = ArchModel::default();
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.exterior = false;
        w.divider = true;
        model.push_wall(w);
        assert!(matches!(build_roof(&model, 0, &test_roof()), Err(RoofError::NoWalls)));

        // A self-crossing (bowtie) ring → error, no partial roof.
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 10.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(0.0, 10.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(0.0, 20.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 20.0), 0.2));
        assert!(matches!(build_roof(&model, 0, &test_roof()), Err(_)));
    }

    #[test]
    fn outset_footprint_rejects_nan_overhang() {
        let mut model = ArchModel::default();
        rectangular_house(&mut model);
        let fp = outer_footprint(&model, 0).unwrap();
        assert!(matches!(outset_footprint(&fp, f64::NAN), Err(RoofError::Degenerate)));
    }

    #[test]
    fn outset_footprint_rejects_negative_overhang() {
        let mut model = ArchModel::default();
        rectangular_house(&mut model);
        let fp = outer_footprint(&model, 0).unwrap();
        assert!(matches!(outset_footprint(&fp, -0.1), Err(RoofError::Degenerate)));
    }

    #[test]
    fn overhang_with_gable_ends_keeps_infinite_slope() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(1)) {
            w.roof_directive = RoofDirective::Gable;
        }
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(3)) {
            w.roof_directive = RoofDirective::Gable;
        }
        let roof = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        assert_eq!(roof.planes.len(), 2, "two gable ends with overhang should give 2 planes");
        for plane in &roof.planes {
            assert!(plane.slope.is_finite(), "gable end planes should have finite slope");
        }
    }

    #[test]
    fn overhang_with_per_wall_pitch() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(0)) {
            w.roof_pitch = Some(4.0);
        }
        let roof = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, pitch_rise: 6.0, pitch_run: 12.0, ..Roof::default() }).unwrap();
        let south_plane = roof.planes.iter().find(|p| p.eave_wall == Some(ArchId(0))).unwrap();
        assert!((south_plane.slope - 4.0 / 12.0).abs() < 1e-12, "south wall plane slope {} != 4/12", south_plane.slope);
        for plane in &roof.planes {
            if plane.eave_wall != Some(ArchId(0)) {
                assert!((plane.slope - 6.0 / 12.0).abs() < 1e-12, "non-south plane slope {} != 6/12", plane.slope);
            }
        }
    }

    #[test]
    fn overhang_gable_roof_plane_count_unchanged() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(1)) {
            w.roof_directive = RoofDirective::Gable;
        }
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(3)) {
            w.roof_directive = RoofDirective::Gable;
        }
        let no_oh = build_roof(&model, 0, &Roof { overhang: 0.0, thickness: 0.0, ..Roof::default() }).unwrap();
        let oh = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        assert_eq!(no_oh.planes.len(), oh.planes.len(), "overhang must not change the plane count for a gable roof");
        assert_eq!(oh.planes.len(), 2, "gable roof should have 2 planes");
    }

    #[test]
    fn overhang_eave_z_uses_wall_height() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(0)) {
            w.height = 3.0;
        }
        let roof = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        let south_plane = roof.planes.iter().find(|p| p.eave_wall == Some(ArchId(0))).unwrap();
        assert!((south_plane.eave_z - 3.0).abs() < 1e-9, "eave_z {} != 3.0 for wall 0", south_plane.eave_z);
        for plane in &roof.planes {
            if plane.eave_wall != Some(ArchId(0)) {
                assert!((plane.eave_z - 2.4).abs() < 1e-9, "eave_z {} != 2.4 for wall {:?}", plane.eave_z, plane.eave_wall);
            }
        }
    }

    #[test]
    fn huge_overhang_still_builds() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &Roof { overhang: 10.0, thickness: 0.0, ..Roof::default() }).unwrap();
        assert_eq!(roof.planes.len(), 4, "a huge overhang should still give 4 planes");
        let sum = projected_area_sum(&roof);
        assert!((sum - 851.64).abs() < 1e-6, "huge overhang projected area sum {} != 851.64", sum);
    }

    #[test]
    fn overhang_with_no_level_defined() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        for plane in &roof.planes {
            assert!((plane.eave_z - 2.4).abs() < 1e-9, "eave_z {} != 2.4 when no level defined", plane.eave_z);
        }
    }

    #[test]
    fn overhang_on_l_shaped_footprint() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(6.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(6.0, 8.0), Vec2::new(6.0, 12.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(6.0, 12.0), Vec2::new(0.0, 12.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 12.0), Vec2::new(0.0, 0.0), 0.2));
        for w in model.walls.iter_mut() {
            w.height = 2.4;
        }
        let roof = build_roof(&model, 0, &Roof { overhang: 0.5, thickness: 0.0, ..Roof::default() }).unwrap();
        assert!(!roof.planes.is_empty(), "L-shaped roof should have at least one plane");
        assert!(projected_area_sum(&roof) > 0.0, "L-shaped roof should have positive projected area");
    }

    #[test]
    fn outset_footprint_merges_collinear_edges() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        let fp = outer_footprint(&model, 0).unwrap();
        assert_eq!(fp.edges.len(), 4, "the two bottom runs must merge");
        let outset = outset_footprint(&fp, 0.5).unwrap();
        assert_eq!(outset.edges.len(), 4, "the outset must keep 4 edges");
    }

    #[test]
    fn roof_with_nan_wall_coords_is_degenerate() {
        let mut model = ArchModel::default();
        let mut w = Wall::new(Vec2::new(f64::NAN, f64::NAN), Vec2::new(f64::NAN, f64::NAN), 0.2);
        w.height = 2.4;
        model.push_wall(w);
        assert!(build_roof(&model, 0, &test_roof()).is_err(), "a house with only NaN walls should fail to build a roof");
    }

    #[test]
    fn roof_with_per_wall_pitch_zero_is_flat() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        if let Some(w) = model.walls.iter_mut().find(|w| w.id == ArchId(0)) {
            w.roof_pitch = Some(0.0);
        }
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        let south_plane = roof.planes.iter().find(|p| p.eave_wall == Some(ArchId(0))).unwrap();
        assert!((south_plane.slope - 0.0).abs() < 1e-12, "south wall plane slope {} != 0.0", south_plane.slope);
    }

    #[test]
    fn roof_with_pitch_run_zero_uses_default() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        let roof = Roof { pitch_rise: 6.0, pitch_run: 0.0, overhang: 0.0, thickness: 0.0, ..Roof::default() };
        let built = build_roof(&model, 0, &roof).unwrap();
        for plane in &built.planes {
            assert!((plane.slope - 0.5).abs() < 1e-12, "plane slope {} != 0.5 (default)", plane.slope);
        }
    }

    #[test]
    fn roof_apex_z_with_no_planes_is_zero() {
        let roof = Roof { planes: Vec::new(), ..Roof::default() };
        assert_eq!(roof_apex_z(&roof), 0.0, "a roof with no planes should have apex z = 0.0");
    }

    #[test]
    fn plane_apex_z_with_empty_ring_is_zero() {
        let plane = RoofPlane { ring: Vec::new(), ..RoofPlane::default() };
        assert_eq!(plane_apex_z(&plane), 0.0, "a plane with an empty ring should have apex z = 0.0");
    }

    #[test]
    fn projected_area_sum_ignores_non_finite() {
        let mut roof = Roof::default();
        roof.planes.push(RoofPlane { projected_area: 10.0, ..RoofPlane::default() });
        roof.planes.push(RoofPlane { projected_area: f64::NAN, ..RoofPlane::default() });
        roof.planes.push(RoofPlane { projected_area: 20.0, ..RoofPlane::default() });
        assert_eq!(projected_area_sum(&roof), 30.0, "projected_area_sum should ignore non-finite values");
    }

    #[test]
    fn footprint_with_three_walls_is_a_triangle() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(5.0, 8.66), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 8.66), Vec2::new(0.0, 0.0), 0.2));
        let fp = outer_footprint(&model, 0).unwrap();
        assert_eq!(fp.outer.len(), 3, "triangle house should have 3 footprint edges");
        assert_eq!(fp.edges.len(), 3);
    }

    #[test]
    fn roof_with_level_elevation_includes_it_in_eave_z() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        // Update the existing level 0's elevation rather than pushing a duplicate.
        if let Some(l) = model.levels.iter_mut().find(|l| l.index == 0) {
            l.elevation = 2.7;
        }
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        for plane in &roof.planes {
            assert!((plane.eave_z - 5.1).abs() < 1e-9, "eave_z {} != 5.1 (2.7 + 2.4)", plane.eave_z);
        }
    }

    #[test]
    fn roof_with_zero_wall_height_uses_level_elevation() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        for w in model.walls.iter_mut() {
            w.height = 0.0;
        }
        let roof = build_roof(&model, 0, &test_roof()).unwrap();
        for plane in &roof.planes {
            assert!((plane.eave_z - 0.0).abs() < 1e-9, "eave_z {} != 0.0 for zero-height walls", plane.eave_z);
        }
    }

    #[test]
    fn footprint_with_exactly_256_edges_is_accepted() {
        let mut model = ArchModel::default();
        for i in 0..256 {
            let a = (i as f64) * (std::f64::consts::PI * 2.0 / 256.0);
            let b = ((i + 1) as f64) * (std::f64::consts::PI * 2.0 / 256.0);
            model.push_wall(Wall::new(Vec2::new(10.0 * a.cos(), 10.0 * a.sin()), Vec2::new(10.0 * b.cos(), 10.0 * b.sin()), 0.2));
        }
        let fp = outer_footprint(&model, 0);
        assert!(fp.is_some(), "footprint with exactly 256 edges should be accepted");
        assert_eq!(fp.unwrap().edges.len(), 256);
    }

    #[test]
    fn roof_with_all_gable_ends_has_no_planes() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        for w in model.walls.iter_mut() {
            w.roof_directive = RoofDirective::Gable;
        }
        let result = build_roof(&model, 0, &test_roof());
        assert!(matches!(result, Err(RoofError::Degenerate)), "all gable ends should produce no planes (degenerate)");
    }

    #[test]
    fn footprint_with_huge_coordinates() {
        let mut model = ArchModel::default();
        let s = 1e9;
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(s, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(s, 0.0), Vec2::new(s, s), 0.2));
        model.push_wall(Wall::new(Vec2::new(s, s), Vec2::new(0.0, s), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, s), Vec2::new(0.0, 0.0), 0.2));
        let fp = outer_footprint(&model, 0).expect("footprint with huge coordinates");
        assert_eq!(fp.outer.len(), 4);
        let area = crate::poly::ring_area(&fp.outer).abs();
        // The outer face extends 0.1 m beyond the center line on each side (wall thickness 0.2).
        let expected = (s + 0.2) * (s + 0.2);
        assert!((area - expected).abs() < 1e6, "area {} != {}", area, expected);
    }

    #[test]
    fn footprint_ignores_interior_divider_walls() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        // Add an interior divider wall across the middle.
        let mut div = Wall::new(Vec2::new(0.0, 4.0), Vec2::new(10.0, 4.0), 0.1);
        div.divider = true;
        div.exterior = false;
        model.push_wall(div);
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 4, "interior divider must not appear in the footprint");
    }

    #[test]
    fn footprint_is_independent_of_wall_heights() {
        let mut model = ArchModel::default();
        house_10_8(&mut model);
        // Give each wall a different height.
        for (i, w) in model.walls.iter_mut().enumerate() {
            w.height = 2.0 + i as f64 * 0.5;
        }
        let fp = outer_footprint(&model, 0).expect("footprint");
        assert_eq!(fp.outer.len(), 4, "wall heights must not affect the footprint shape");
    }

    #[test]
    fn footprint_with_nan_wall_endpoint_is_rejected() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        // One endpoint is NaN.
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(f64::NAN, 0.0), 0.2));
        assert!(outer_footprint(&model, 0).is_none(), "a wall with a NaN endpoint must be rejected");
    }

    #[test]
    fn footprint_with_a_gap_is_rejected() {
        let mut model = ArchModel::default();
        // A square with a gap in the top edge
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(5.0, 8.0), 0.2));
        // Gap from (5,8) to (0,8)
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        let fp = outer_footprint(&model, 0);
        assert!(fp.is_none(), "a wall ring with a gap should be rejected");
    }

    #[test]
    fn footprint_with_nearly_collinear_walls_not_merged() {
        let mut model = ArchModel::default();
        // Two walls that are nearly collinear but not quite (a very small angle)
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(5.0, 0.0), Vec2::new(10.0, 1e-4), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 1e-4), Vec2::new(10.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.2));
        let fp = outer_footprint(&model, 0).expect("footprint");
        // The two nearly collinear walls should not be merged (angle is too large)
        assert_eq!(fp.edges.len(), 5, "nearly collinear walls should not be merged");
    }

    #[test]
    fn footprint_with_thin_walls() {
        let mut model = ArchModel::default();
        model.push_wall(Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.01));
        model.push_wall(Wall::new(Vec2::new(10.0, 0.0), Vec2::new(10.0, 8.0), 0.01));
        model.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.01));
        model.push_wall(Wall::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, 0.0), 0.01));
        let fp = outer_footprint(&model, 0).expect("footprint with thin walls");
        assert_eq!(fp.outer.len(), 4);
        let min_x = fp.outer.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max_x = fp.outer.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        let min_y = fp.outer.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
        let max_y = fp.outer.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
        assert!((min_x + 0.005).abs() < 1e-6, "min_x {} != -0.005", min_x);
        assert!((max_x - 10.005).abs() < 1e-6, "max_x {} != 10.005", max_x);
        assert!((min_y + 0.005).abs() < 1e-6, "min_y {} != -0.005", min_y);
        assert!((max_y - 8.005).abs() < 1e-6, "max_y {} != 8.005", max_y);
    }

    // --- hardening tests for the ring helpers ---

    #[test]
    fn ring_origin_empty_returns_zero() {
        let edges: Vec<FootprintEdge> = Vec::new();
        let origin = ring_origin(&edges);
        assert!(origin.near(Vec2::ZERO, 1e-12), "empty edges should give Vec2::ZERO origin");
    }

    #[test]
    fn ring_origin_ignores_nan_endpoints() {
        let edges = vec![fe(0, (f64::NAN, f64::NAN), (f64::NAN, f64::NAN)), fe(1, (3.0, 4.0), (5.0, 6.0))];
        let origin = ring_origin(&edges);
        assert!((origin.x - 3.0).abs() < 1e-12, "origin.x {} != 3.0", origin.x);
        assert!((origin.y - 4.0).abs() < 1e-12, "origin.y {} != 4.0", origin.y);
    }

    #[test]
    fn walk_ring_rejects_figure_eight() {
        // Two loops sharing a vertex: the shared vertex has 4 ends, so walk_ring must reject.
        let edges = vec![
            fe(0, (0.0, 0.0), (1.0, 0.0)),
            fe(1, (1.0, 0.0), (1.0, 1.0)),
            fe(2, (1.0, 1.0), (0.0, 0.0)),
            fe(3, (0.0, 0.0), (0.0, 1.0)),
            fe(4, (0.0, 1.0), (1.0, 1.0)),
        ];
        let origin = ring_origin(&edges);
        let result = walk_ring(&edges, origin);
        assert!(result.is_none(), "figure-8 (vertex with 4 ends) must be rejected");
    }

    #[test]
    fn walk_ring_rejects_fewer_than_three_edges() {
        let edges = vec![fe(0, (0.0, 0.0), (1.0, 0.0)), fe(1, (1.0, 0.0), (0.0, 0.0))];
        let origin = ring_origin(&edges);
        let result = walk_ring(&edges, origin);
        assert!(result.is_none(), "fewer than 3 edges must be rejected");
    }

    #[test]
    fn walk_ring_minimal_triangle() {
        let edges = vec![fe(0, (0.0, 0.0), (1.0, 0.0)), fe(1, (1.0, 0.0), (0.5, 1.0)), fe(2, (0.5, 1.0), (0.0, 0.0))];
        let origin = ring_origin(&edges);
        let ring = walk_ring(&edges, origin).expect("triangle should walk");
        assert_eq!(ring.len(), 3);
        for i in 0..3 {
            assert!(ring[i].b.near(ring[(i + 1) % 3].a, 1e-6), "edge {} does not meet the next", i);
        }
    }

    #[test]
    fn prune_spurs_drops_zero_length_edges() {
        // A square with a zero-length edge at one corner.
        let mut edges = vec![
            fe(0, (0.0, 0.0), (4.0, 0.0)),
            fe(1, (4.0, 0.0), (4.0, 4.0)),
            fe(2, (4.0, 4.0), (0.0, 4.0)),
            fe(3, (0.0, 4.0), (0.0, 0.0)),
            fe(4, (4.0, 4.0), (4.0, 4.0)), // zero-length
        ];
        let origin = ring_origin(&edges);
        prune_spurs(&mut edges, origin);
        assert_eq!(edges.len(), 4, "zero-length edge should be pruned");
        assert!(walk_ring(&edges, origin).is_some(), "ring should still walk after pruning");
    }

    #[test]
    fn components_single_edge() {
        let edges = vec![fe(0, (0.0, 0.0), (1.0, 0.0))];
        let origin = ring_origin(&edges);
        let comps = components(&edges, origin);
        assert_eq!(comps.len(), 1, "one edge should give one component");
        assert_eq!(comps[0], vec![0], "the component should contain edge 0");
    }

    #[test]
    fn components_deterministic_order() {
        // Two separate edges; components must be sorted by first index.
        let edges = vec![fe(0, (10.0, 10.0), (11.0, 10.0)), fe(1, (0.0, 0.0), (1.0, 0.0))];
        let origin = ring_origin(&edges);
        let comps = components(&edges, origin);
        assert_eq!(comps.len(), 2);
        assert_eq!(comps[0], vec![0], "first component must be edge 0 (lower index)");
        assert_eq!(comps[1], vec![1], "second component must be edge 1");
    }

    #[test]
    fn merge_straight_does_not_collapse_256_gon() {
        // A regular 256-gon of radius 10: turn angle ~0.0245 rad, far above the 1e-9 tolerance.
        let mut ring = Vec::with_capacity(256);
        for i in 0..256 {
            let a = (i as f64) * (std::f64::consts::PI * 2.0 / 256.0);
            let b = ((i + 1) as f64) * (std::f64::consts::PI * 2.0 / 256.0);
            ring.push(fe(i as u32, (10.0 * a.cos(), 10.0 * a.sin()), (10.0 * b.cos(), 10.0 * b.sin())));
        }
        let origin = ring_origin(&ring);
        merge_straight(&mut ring, 0.0);
        assert_eq!(ring.len(), 256, "a 256-gon must not be collapsed by merge_straight");
    }

    #[test]
    fn merge_straight_with_exact_collinear() {
        // Three collinear edges: (0,0)-(1,0), (1,0)-(2,0), (2,0)-(3,0) plus two to close.
        let mut ring = vec![
            fe(0, (0.0, 0.0), (1.0, 0.0)),
            fe(1, (1.0, 0.0), (2.0, 0.0)),
            fe(2, (2.0, 0.0), (3.0, 0.0)),
            fe(3, (3.0, 0.0), (3.0, 1.0)),
            fe(4, (3.0, 1.0), (0.0, 1.0)),
            fe(5, (0.0, 1.0), (0.0, 0.0)),
        ];
        let origin = ring_origin(&ring);
        merge_straight(&mut ring, 0.0);
        // The three bottom edges should merge into one.
        assert_eq!(ring.len(), 4, "three collinear edges should merge into one");
    }

    #[test]
    fn merge_straight_opposite_direction_not_merged() {
        // Two edges that meet at a point but go in opposite directions (dot < 0).
        // (0,0)-(1,0) and (1,0)-(0,0) would be degenerate; instead use a V shape.
        let mut ring = vec![fe(0, (0.0, 0.0), (1.0, 0.0)), fe(1, (1.0, 0.0), (0.5, 1.0)), fe(2, (0.5, 1.0), (0.0, 0.0))];
        let origin = ring_origin(&ring);
        merge_straight(&mut ring, 0.0);
        // None of these are collinear in the same direction, so no merge.
        assert_eq!(ring.len(), 3, "non-collinear edges must not be merged");
    }

    #[test]
    fn vkey_huge_coordinates_with_origin() {
        // Georeferenced coordinates: origin at (5e6, 4e6), point at (5e6 + 1.5, 4e6 + 2.5).
        let origin = Vec2::new(5_000_000.0, 4_000_000.0);
        let p = Vec2::new(5_000_001.5, 4_000_002.5);
        let key = vkey(p, origin);
        assert_eq!(key, (1_500_000, 2_500_000), "huge coords with origin should quantise correctly");
    }

    #[test]
    fn vkey_negative_coordinates() {
        let origin = Vec2::new(-10.0, -10.0);
        let p = Vec2::new(-9.999999, -9.999998);
        let key = vkey(p, origin);
        // (-9.999999 - (-10)) / 1e-6 = 1.0 -> 1
        // (-9.999998 - (-10)) / 1e-6 = 2.0 -> 2
        assert_eq!(key, (1, 2), "negative coords with origin should quantise correctly");
    }

    #[test]
    fn walk_ring_rejects_equal_end_keys() {
        // An edge whose two ends quantise to the same key (too short).
        let edges = vec![
            fe(0, (0.0, 0.0), (0.0, 0.0)), // zero-length
            fe(1, (0.0, 0.0), (1.0, 0.0)),
            fe(2, (1.0, 0.0), (0.0, 0.0)),
        ];
        let origin = ring_origin(&edges);
        let result = walk_ring(&edges, origin);
        assert!(result.is_none(), "edge with equal end keys must be rejected");
    }

    /// Two levels (0 at 0.0 m, 1 at 2.7 m, ceilings 2.4 m) and a 10 × 8 ring on each; the south
    /// wall is one wall from level 0's floor to level 1's ceiling when `spanning`.
    fn two_level_house(spanning: bool) -> ArchModel {
        use cadcraft_doc::Level;
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Level::default() });
        m.levels.push(Level { index: 1, elevation: 2.7, ceiling_height: 2.4, ..Level::default() });
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)];
        for level in 0..2u32 {
            for i in 0..4 {
                let (a, b) = (pts[i], pts[(i + 1) % 4]);
                if i == 0 && spanning {
                    if level == 0 {
                        let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
                        w.base_level = 0;
                        w.top_level = Some(1);
                        m.push_wall(w);
                    }
                    continue;
                }
                let mut w = Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2);
                w.base_level = level;
                w.height = 2.4;
                m.push_wall(w);
            }
        }
        m
    }

    #[test]
    fn a_spanning_wall_bounds_rooms_on_every_level_it_spans() {
        let m = two_level_house(true);
        for level in 0..2 {
            let rooms = crate::room::detect_rooms_at_level(&m, level);
            assert_eq!(rooms.len(), 1, "level {level} should have one room");
        }
    }

    #[test]
    fn a_spanning_wall_is_in_each_levels_footprint() {
        let m = two_level_house(true);
        let span = m.walls.iter().find(|w| w.top_level.is_some()).map(|w| w.id).expect("spanning wall");
        for level in 0..2 {
            let fp = outer_footprint(&m, level).expect("footprint");
            assert!(fp.edges.iter().any(|e| e.wall == span), "level {level} footprint lacks the spanning wall");
        }
    }

    #[test]
    fn roofauto_on_the_top_level_uses_the_spanning_wall_as_an_eave() {
        let m = two_level_house(true);
        let span = m.walls.iter().find(|w| w.top_level.is_some()).map(|w| w.id).expect("spanning wall");
        let fp = footprint_of(&m, 1, true).expect("eave footprint");
        assert!(fp.edges.iter().any(|e| e.wall == span));
        // Its top is not level 0's ceiling, so it carries no eave there.
        assert!(footprint_of(&m, 0, true).is_none());
        assert!(roof_geometry(&m, 1, &test_roof()).is_ok());
        assert_eq!(top_level(&m), 1);
    }

    #[test]
    fn single_level_models_are_unchanged() {
        let mut m = ArchModel::default();
        house_10_8(&mut m);
        let a = outer_footprint(&m, 0).expect("footprint");
        let b = footprint_of(&m, 0, true).expect("eave footprint");
        assert_eq!(a, b);
        assert_eq!(crate::room::detect_rooms_at_level(&m, 0).len(), 1);
        assert!(crate::room::detect_rooms_at_level(&m, 1).is_empty());
    }

    #[test]
    fn top_level_empty_model_returns_zero() {
        let m = ArchModel::default();
        assert_eq!(top_level(&m), 0);
    }

    #[test]
    fn top_level_only_interior_walls_uses_levels() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ..Level::default() });
        m.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ..Level::default() });
        // Only an interior divider wall.
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.exterior = false;
        w.divider = true;
        m.push_wall(w);
        // No exterior walls → falls through to the highest level.
        assert_eq!(top_level(&m), 1);
    }

    #[test]
    fn top_level_wall_with_missing_top_level_uses_base() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ..Level::default() });
        // Wall on level 0, top_level set to a level that does not exist.
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.exterior = true;
        w.base_level = 0;
        w.top_level = Some(99);
        m.push_wall(w);
        assert_eq!(top_level(&m), 0);
    }

    #[test]
    fn top_level_wall_with_missing_base_level_is_skipped() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ..Level::default() });
        // Wall on a level that does not exist.
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.exterior = true;
        w.base_level = 5;
        m.push_wall(w);
        // Wall is skipped; falls through to the highest level.
        assert_eq!(top_level(&m), 0);
    }

    #[test]
    fn top_level_nan_elevation_is_skipped() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ..Level::default() });
        m.levels.push(Level { index: 1, name: "NaN".into(), elevation: f64::NAN, ..Level::default() });
        // Wall on level 0.
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.exterior = true;
        w.base_level = 0;
        m.push_wall(w);
        // Level 1 has NaN elevation → skipped; level 0 wins.
        assert_eq!(top_level(&m), 0);
    }

    #[test]
    fn top_level_tie_in_elevation_picks_higher_index() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, name: "A".into(), elevation: 0.0, ..Level::default() });
        m.levels.push(Level { index: 1, name: "B".into(), elevation: 0.0, ..Level::default() });
        m.levels.push(Level { index: 2, name: "C".into(), elevation: 0.0, ..Level::default() });
        // Walls on all three levels, same elevation.
        for level in 0..3u32 {
            let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
            w.exterior = true;
            w.base_level = level;
            m.push_wall(w);
        }
        assert_eq!(top_level(&m), 2);
    }

    #[test]
    fn top_level_single_wall_returns_its_level() {
        let mut m = ArchModel::default();
        m.levels.push(Level { index: 0, name: "Main".into(), elevation: 0.0, ..Level::default() });
        let mut w = Wall::new(Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), 0.2);
        w.exterior = true;
        w.base_level = 0;
        m.push_wall(w);
        assert_eq!(top_level(&m), 0);
    }
}
