//! The outer faces of the buildings of a level, for its floor. The roof's footprint is that outline too where every
//! wall ends at a corner; where outside walls end on one another, as at a garage beside a house, it is traced here.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchId, Wall};
use cadcraft_geom::Vec2;
use cadcraft_geom::region::{curve_groups, outline_edges};

use crate::roof::{Footprint, FootprintEdge};

/// Points this near are one (m).
const TOL: f64 = 1e-6;
/// The least floor worth a frame (square metres).
const LEAST_FLOOR: f64 = 0.5;

/// Whether every edge of `print` lies along the outer face of its wall.
fn is_true(model: &ArchModel, print: &Footprint) -> bool {
    print.edges.iter().all(|e| {
        let Some(w) = model.wall(e.wall) else { return false };
        let dir = (w.end - w.start).normalized();
        let off = |p: Vec2| (dir.cross(p - w.start).abs() - w.thickness / 2.0).abs() < 1e-3;
        w.is_curved() || (off(e.a) && off(e.b))
    })
}

/// Whether `w` is one of the outside walls of `level`.
fn is_outer(model: &ArchModel, level: u32, w: &Wall) -> bool {
    w.exterior && !w.divider && w.start.is_finite() && w.end.is_finite() && crate::room::wall_on_level(model, w, level)
}

/// The outlines of the buildings of `level`, the largest first; `prints` are its footprints as the roof has them.
pub(in crate::frame) fn outlines(model: &ArchModel, level: u32, prints: &[Footprint]) -> Vec<Footprint> {
    if !prints.is_empty() && prints.iter().all(|p| is_true(model, p)) {
        let walls: Vec<&Wall> = model.walls.iter().filter(|w| is_outer(model, level, w)).collect();
        if hold_all(prints, &walls) {
            return prints.to_vec();
        }
    }
    if crate::flat::has_curves(model) {
        let flat = crate::flat::flatten(model);
        let mut out = traced(&flat.model, level);
        out.iter_mut().flat_map(|p| &mut p.edges).for_each(|e| e.wall = flat.wall_of(e.wall));
        return out;
    }
    traced(model, level)
}

/// The outline of `walls` from their middle lines alone, when they make one building and each of them ends on the line
/// of another or stands free.
fn by_lines(walls: &[Wall]) -> Option<Footprint> {
    let lines: Vec<Vec<Vec2>> = walls.iter().map(|w| vec![w.start, w.end]).collect();
    let (ring, owners) = outline_edges(&lines, TOL, 0.0)?;
    let owner = |k: Option<usize>| walls.get(k?);
    let mut edges: Vec<(Vec2, &Wall)> = Vec::with_capacity(ring.len());
    for (p, k) in ring.iter().zip(owners) {
        let w = owner(k)?;
        if edges.last().is_none_or(|(_, before)| before.id != w.id) {
            edges.push((*p, w));
        }
    }
    if edges.len() > 1 && edges.first().zip(edges.last()).is_some_and(|(a, b)| a.1.id == b.1.id) {
        edges.remove(0);
    }
    let middle: Vec<Vec2> = edges.iter().map(|e| e.0).collect();
    let by: Vec<f64> = edges.iter().map(|e| -e.1.thickness / 2.0).collect();
    let outer = super::area::inset(&middle, &by)?;
    let ring: Vec<Vec2> = outer.iter().map(|p| p.0).collect();
    let wall = |k: Option<usize>, i: usize| edges[k.unwrap_or_else(|| i % edges.len())].1.id;
    let ids: Vec<ArchId> = outer.iter().enumerate().map(|(i, p)| wall(p.1, i)).collect();
    let print = Footprint::of(ring, ids.into_iter());
    hold_all(std::slice::from_ref(&print), &walls.iter().collect::<Vec<_>>()).then_some(print)
}

/// Whether every one of `walls` is in one of `prints`, or stands free at one end: one outside that is fixed to others at
/// both was left out of them.
fn hold_all(prints: &[Footprint], walls: &[&Wall]) -> bool {
    let free = |p: Vec2, w: &Wall| {
        let near = |o: &Wall| crate::poly::point_segment_dist(p, o.start, o.end) < (o.thickness + w.thickness) / 2.0 + 0.02;
        !walls.iter().any(|o| o.id != w.id && near(o))
    };
    let inside = |w: &Wall| prints.iter().any(|f| cadcraft_geom::point_in_polygon(&f.outer, w.start.mid(w.end)));
    walls.iter().all(|w| inside(w) || free(w.start, w) || free(w.end, w))
}

fn traced(model: &ArchModel, level: u32) -> Vec<Footprint> {
    let walls: Vec<Wall> = model.walls.iter().filter(|w| is_outer(model, level, w)).cloned().collect();
    if walls.len() < 3 {
        return Vec::new();
    }
    if let Some(print) = by_lines(&walls) {
        return vec![print];
    }
    let alone = ArchModel { walls, types: model.types.clone(), levels: model.levels.clone(), ..Default::default() };
    let shapes = crate::join::solve_joins(&alone);
    let closed = |ring: &Vec<Vec2>| ring.iter().chain(ring.first()).copied().collect::<Vec<Vec2>>();
    let rings: Vec<Vec<Vec2>> = shapes.iter().map(|s| closed(&s.polygon)).collect();
    // Most often all of it hangs together.
    let mut groups: Vec<(Vec<usize>, (Vec<Vec2>, Vec<Option<usize>>))> = Vec::new();
    match outline_edges(&rings, TOL, 0.0) {
        Some(whole) => groups.push(((0..rings.len()).collect(), whole)),
        None => {
            for group in curve_groups(&rings, TOL, 0.0).unwrap_or_default() {
                let here: Vec<Vec<Vec2>> = group.curves.iter().filter_map(|k| rings.get(*k)).cloned().collect();
                groups.extend(outline_edges(&here, TOL, 0.0).map(|line| (group.curves, line)));
            }
        }
    }
    let mut out: Vec<(f64, Footprint)> = Vec::new();
    for (curves, (ring, owners)) in groups {
        let owner = |k: Option<usize>| k.and_then(|k| curves.get(k)).and_then(|k| shapes.get(*k)).map_or(ArchId(u32::MAX), |s| s.id);
        let edges = without_stubs(&alone, Footprint::of(ring, owners.into_iter().map(owner)).edges);
        let print = Footprint::of(edges.iter().map(|e| e.a).collect(), edges.iter().map(|e| e.wall));
        let area = crate::poly::ring_area(&print.outer).abs();
        // One wall round nothing has the area of its own body.
        let bodies: f64 = curves.iter().filter_map(|k| shapes.get(*k)).map(|s| crate::poly::ring_area(&s.polygon).abs()).sum();
        if edges.len() >= 3 && area > bodies + LEAST_FLOOR && crate::poly::is_simple(&print.outer) {
            out.push((area, print));
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.into_iter().map(|(_, p)| p).collect()
}

/// `edges`, a closed ring, without the walls that stick out of it, and with the pieces of one face as one edge.
fn without_stubs(model: &ArchModel, mut edges: Vec<FootprintEdge>) -> Vec<FootprintEdge> {
    let dir = |e: &FootprintEdge| (e.b - e.a).normalized();
    loop {
        let n = edges.len();
        if n < 4 {
            return edges;
        }
        let straight = |k: usize| {
            let (p, q) = (&edges[k], &edges[(k + 1) % n]);
            p.wall == q.wall && dir(p).cross(dir(q)).abs() < 1e-6 && dir(p).dot(dir(q)) > 0.0
        };
        if let Some(k) = (0..n).find(|k| straight(*k)) {
            let next = edges[(k + 1) % n].b;
            edges[k].b = next;
            edges.remove((k + 1) % n);
            continue;
        }
        // Out along one face, across the end and back along the other one.
        let stub = |k: usize| {
            let (p, end, q) = (&edges[k], &edges[(k + 1) % n], &edges[(k + 2) % n]);
            let thick = model.wall(end.wall).map_or(0.0, |w| w.thickness);
            p.wall == q.wall && p.wall == end.wall && dir(p).dot(dir(q)) < -0.99 && end.a.dist(end.b) < thick * 1.5
        };
        let Some(k) = (0..n).find(|k| stub(*k)) else { return edges };
        let (from, to) = (edges[k].a, edges[(k + 2) % n].b);
        let before = edges[(k + n - 1) % n].wall;
        let mut left: Vec<FootprintEdge> = (3..n).map(|i| edges[(k + i) % n].clone()).collect();
        if from.dist(to) > TOL {
            left.extend(Footprint::of(vec![from, to], std::iter::once(before)).edges);
        }
        edges = left;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::wall_tests::{at, round};

    /// A garage on the side of a house, and a wall that sticks out of it.
    #[test]
    fn a_garage_beside_a_house_is_one_outline_with_it() {
        let mut m = round(&[(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)]);
        for (a, b) in [((8.0, 0.0), (14.0, 0.0)), ((14.0, 0.0), (14.0, 5.0)), ((14.0, 5.0), (8.0, 5.0)), ((0.0, 3.0), (-2.0, 3.0))] {
            m.push_wall(Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2));
        }
        let found = outlines(&m, 0, &crate::roof::outer_footprints(&m, 0));
        assert_eq!(found.len(), 1);
        assert!(is_true(&m, &found[0]), "{:?}", found[0]);
        let area = crate::poly::ring_area(&found[0].outer).abs();
        assert!((area - (8.2 * 6.2 + 6.0 * 5.2)).abs() < 1e-3, "{area}");
        // A house by itself and one beside it.
        let two = round(&[(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)]);
        let (by_itself, roof) = (outlines(&two, 0, &[]), crate::roof::outer_footprints(&two, 0));
        let size = |p: &Footprint| crate::poly::ring_area(&p.outer).abs();
        assert!(by_itself.len() == 1 && is_true(&two, &by_itself[0]) && (size(&by_itself[0]) - size(&roof[0])).abs() < 1e-6, "{by_itself:?}");
        let mut line = ArchModel::default();
        for x in [0.0, 4.0, 8.0] {
            line.push_wall(Wall::new(at(x, 0.0), at(x + 4.0, 0.0), 0.2));
        }
        assert!(outlines(&line, 0, &[]).is_empty());
    }
}
