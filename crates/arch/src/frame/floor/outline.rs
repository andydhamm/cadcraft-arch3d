//! The outer faces of the buildings of a level, for its floor. The roof's footprint is that outline too where every
//! wall ends at a corner; where outside walls end on one another, as at a garage beside a house, it is traced here.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchId, Wall};
use cadcraft_geom::Vec2;
use cadcraft_geom::region::{curve_groups, outline_edges};

use crate::frame::meet::{Bounds, bounds, near};
use crate::roof::{Footprint, FootprintEdge};

/// Points this near are one (m).
const TOL: f64 = 1e-6;
/// The least floor worth a frame (square metres).
const LEAST_FLOOR: f64 = 0.5;
/// How far apart the faces of two walls are at most that touch (m).
const TOUCHES: f64 = 0.02;

/// Whether every edge of `print` lies along the outer face of its wall.
fn is_true(model: &ArchModel, print: &Footprint) -> bool {
    print.edges.iter().all(|e| {
        let Some(w) = model.wall(e.wall) else { return false };
        let dir = (w.end - w.start).normalized();
        let off = |p: Vec2| (dir.cross(p - w.start).abs() - w.thickness / 2.0).abs() < 1e-3;
        w.is_curved() || (off(e.a) && off(e.b))
    })
}

/// The outside walls of `level`.
fn outside_walls(model: &ArchModel, level: u32) -> Vec<&Wall> {
    let on = |w: &&Wall| w.exterior && !w.divider && w.start.is_finite() && w.end.is_finite() && crate::room::wall_on_level(model, w, level);
    model.walls.iter().filter(on).collect()
}

/// Those of `walls` that go round something: without those that stand free at one end, and without the
/// ones that do when these are gone.
fn round_something(walls: Vec<&Wall>) -> Vec<&Wall> {
    let boxes: Vec<Bounds> = walls.iter().map(|w| bounds(w.start, w.end, w.thickness / 2.0 + TOUCHES)).collect();
    // The walls at both ends of each.
    let at = |i: usize, p: Vec2| {
        let touches = |j: &usize| {
            let (w, o) = (walls[i], walls[*j]);
            near(&boxes[i], &boxes[*j]) && crate::poly::point_segment_dist(p, o.start, o.end) < (w.thickness + o.thickness) / 2.0 + TOUCHES
        };
        (0..walls.len()).filter(|j| *j != i).filter(touches).collect::<Vec<usize>>()
    };
    let ends: Vec<[Vec<usize>; 2]> = walls.iter().enumerate().map(|(i, w)| [at(i, w.start), at(i, w.end)]).collect();
    let mut there = vec![true; walls.len()];
    loop {
        let before = there.iter().filter(|t| **t).count();
        for i in (0..walls.len()).chain((0..walls.len()).rev()) {
            there[i] = there[i] && (walls[i].is_curved() || ends[i].iter().all(|e| e.iter().any(|j| there[*j])));
        }
        if there.iter().filter(|t| **t).count() == before {
            break;
        }
    }
    walls.into_iter().zip(there).filter(|(_, t)| *t).map(|(w, _)| w).collect()
}

/// Whether every one of `walls` is in one of `prints`.
fn hold_all(prints: &[Footprint], walls: &[&Wall]) -> bool {
    walls.iter().all(|w| prints.iter().any(|f| cadcraft_geom::point_in_polygon(&f.outer, w.start.mid(w.end))))
}

/// The outlines of the buildings of `level`, the largest first; `prints` are its footprints as the roof has them.
pub(in crate::frame) fn outlines(model: &ArchModel, level: u32, prints: &[Footprint]) -> Vec<Footprint> {
    let all = outside_walls(model, level);
    let true_ones = !prints.is_empty() && prints.iter().all(|p| is_true(model, p));
    if true_ones && hold_all(prints, &all) {
        return prints.to_vec();
    }
    let walls = round_something(all);
    if walls.len() < 3 && !walls.iter().any(|w| w.is_curved()) {
        return Vec::new();
    }
    if true_ones && hold_all(prints, &walls) {
        return prints.to_vec();
    }
    let alone =
        ArchModel { walls: walls.into_iter().cloned().collect(), types: model.types.clone(), levels: model.levels.clone(), ..Default::default() };
    if crate::flat::has_curves(&alone) {
        let flat = crate::flat::flatten(&alone);
        let mut out = traced(&flat.model);
        out.iter_mut().flat_map(|p| &mut p.edges).for_each(|e| e.wall = flat.wall_of(e.wall));
        return out;
    }
    by_lines(&alone.walls).map_or_else(|| traced(&alone), |p| vec![p])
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

/// The outlines of the walls of `alone` from their bodies.
fn traced(alone: &ArchModel) -> Vec<Footprint> {
    let shapes = crate::join::solve_joins(alone);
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
        let edges = of_one_face(Footprint::of(ring, owners.into_iter().map(owner)).edges);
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

/// `edges`, a closed ring, with the pieces of one face as one edge.
fn of_one_face(mut edges: Vec<FootprintEdge>) -> Vec<FootprintEdge> {
    let dir = |e: &FootprintEdge| (e.b - e.a).normalized();
    let mut k = 0;
    while k < edges.len() && edges.len() > 3 {
        let next = (k + 1) % edges.len();
        let (p, q) = (&edges[k], &edges[next]);
        if p.wall == q.wall && dir(p).cross(dir(q)).abs() < 1e-6 && dir(p).dot(dir(q)) > 0.0 {
            edges[k].b = edges[next].b;
            edges.remove(next);
            k = k.min(edges.len() - 1);
        } else {
            k += 1;
        }
    }
    edges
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
