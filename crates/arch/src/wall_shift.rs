//! Shifting walls sideways while they stay joined: how the line of a wall moves when its type gets thicker and one of its
//! faces is to stay where it is.

use std::collections::BTreeMap;

use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, line_line_infinite};

use crate::graph::WallGraph;
use crate::join::{ENDPOINT_TOL, End, share_level};

/// Two shifts this near are the same (m).
const SAME: f64 = 1e-9;

/// Where the walls go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shifted {
    /// The new ends of every wall that moves.
    pub ends: BTreeMap<ArchId, (Vec2, Vec2)>,
    /// The walls that were to move but could not without coming apart from another one: they keep their line.
    pub kept: Vec<ArchId>,
}

/// Walls in one line, end to end: they move together.
struct Chain {
    walls: Vec<ArchId>,
    /// A point on the line and its direction.
    at: Vec2,
    dir: Vec2,
    /// How far it moves to its left (m).
    by: f64,
    wanted: bool,
}

/// Move the line of each wall in `want` that far to its left, and with it whatever is joined to it: ends that meet still
/// meet, and a wall that ends on another one still does. Walls that can't move so keep their line. Curved walls never move.
pub fn shift_walls(model: &ArchModel, want: &BTreeMap<ArchId, f64>) -> Shifted {
    if want.values().all(|v| v.abs() < SAME) {
        return Shifted::default();
    }
    let graph = WallGraph::build(model);
    let mut chains = chains(model, &graph, want);
    let of: BTreeMap<ArchId, usize> = chains.iter().enumerate().flat_map(|(i, c)| c.walls.iter().map(move |w| (*w, i))).collect();
    let nodes = nodes(model, &graph, &of);
    // Hold still what does not fit, until everything does.
    loop {
        let stuck: Vec<usize> = nodes.iter().filter(|n| place(&chains, n).is_none()).flat_map(|n| n.chains.iter().copied()).collect();
        let mut held = false;
        for i in stuck {
            if let Some(c) = chains.get_mut(i).filter(|c| c.by.abs() > SAME) {
                c.by = 0.0;
                held = true;
            }
        }
        if !held {
            break;
        }
    }
    let mut out = Shifted::default();
    for n in &nodes {
        let Some(p) = place(&chains, n) else { continue };
        for (id, end) in &n.ends {
            let Some(w) = model.wall(*id) else { continue };
            let ends = out.ends.entry(*id).or_insert((w.start, w.end));
            match end {
                End::Start => ends.0 = p,
                End::End => ends.1 = p,
            }
        }
    }
    out.ends.retain(|id, e| model.wall(*id).is_some_and(|w| w.start.dist(e.0) > SAME || w.end.dist(e.1) > SAME));
    for c in chains.iter().filter(|c| c.wanted && c.by.abs() <= SAME) {
        out.kept.extend(c.walls.iter().filter(|w| want.get(w).is_some_and(|v| v.abs() > SAME)));
    }
    out.kept.sort_unstable();
    out
}

/// The walls of `model` in their lines, each with how far it is to go.
fn chains(model: &ArchModel, graph: &WallGraph, want: &BTreeMap<ArchId, f64>) -> Vec<Chain> {
    let place: BTreeMap<ArchId, usize> = model.walls.iter().enumerate().map(|(i, w)| (w.id, i)).collect();
    let mut group: Vec<usize> = (0..model.walls.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while let Some(&up) = group.get(i) {
            if up == i {
                break;
            }
            i = up;
        }
        i
    }
    for ends in graph.clusters() {
        for (k, (a, _)) in ends.iter().enumerate() {
            for (b, _) in ends.iter().skip(k + 1) {
                let (Some(&i), Some(&j)) = (place.get(a), place.get(b)) else { continue };
                let (Some(v), Some(w)) = (model.walls.get(i), model.walls.get(j)) else { continue };
                if in_line(v, w) && share_level(model, v, w) {
                    let (i, j) = (root(&mut group, i), root(&mut group, j));
                    if let Some(slot) = group.get_mut(i.max(j)) {
                        *slot = i.min(j);
                    }
                }
            }
        }
    }
    let mut out: BTreeMap<usize, Chain> = BTreeMap::new();
    for (i, w) in model.walls.iter().enumerate() {
        let dir = (w.end - w.start).normalized();
        let by = if w.is_curved() { 0.0 } else { want.get(&w.id).copied().unwrap_or(0.0) };
        let asked = want.get(&w.id).is_some_and(|v| v.abs() > SAME);
        let c = out.entry(root(&mut group, i)).or_insert_with(|| Chain {
            walls: Vec::new(),
            at: w.start,
            dir,
            by: if dir.dot(dir) > 0.0 { by } else { 0.0 },
            wanted: false,
        });
        // The same way to the left of the first wall's line, or none goes.
        let same = if c.dir.dot(dir) < 0.0 { -by } else { by };
        if (c.by - same).abs() > SAME {
            c.by = 0.0;
        }
        c.wanted |= asked;
        c.walls.push(w.id);
    }
    out.into_values().collect()
}

/// Whether two straight walls that meet are in one line.
fn in_line(a: &Wall, b: &Wall) -> bool {
    let (d, e) = ((a.end - a.start).normalized(), (b.end - b.start).normalized());
    !a.is_curved() && !b.is_curved() && d.cross(e).abs() < SAME && (b.start - a.start).cross(d).abs() < ENDPOINT_TOL
}

/// Wall ends in one place, with the lines through it.
struct Node {
    at: Vec2,
    ends: Vec<(ArchId, End)>,
    chains: Vec<usize>,
}

fn nodes(model: &ArchModel, graph: &WallGraph, of: &BTreeMap<ArchId, usize>) -> Vec<Node> {
    graph
        .clusters()
        .filter_map(|ends| {
            let ends = ends.to_vec();
            let (id, end) = ends.first()?;
            let first = model.wall(*id)?;
            let at = end.point(first);
            let mut chains: Vec<usize> = ends.iter().filter_map(|(id, _)| of.get(id).copied()).collect();
            // A wall this place lies on, too.
            for w in model.walls.iter().filter(|w| !ends.iter().any(|(id, _)| *id == w.id)) {
                let on = if w.is_curved() {
                    w.path().is_some_and(|p| {
                        let (u, n) = p.project(at);
                        n.abs() < 1e-3 && u > ENDPOINT_TOL && u < p.length() - ENDPOINT_TOL
                    })
                } else {
                    let d = (w.end - w.start).normalized();
                    let u = (at - w.start).dot(d);
                    (at - w.start).cross(d).abs() < ENDPOINT_TOL && u > ENDPOINT_TOL && u < w.start.dist(w.end) - ENDPOINT_TOL
                };
                if on && ends.iter().any(|(id, _)| model.wall(*id).is_some_and(|v| share_level(model, v, w))) {
                    chains.extend(of.get(&w.id).copied());
                }
            }
            chains.sort_unstable();
            chains.dedup();
            Some(Node { at, ends, chains })
        })
        .collect()
}

/// Where the place `n` goes: on every line through it after they have moved. `None` when there is no such place.
fn place(chains: &[Chain], n: &Node) -> Option<Vec2> {
    let lines: Vec<&Chain> = n.chains.iter().filter_map(|c| chains.get(*c)).collect();
    if lines.iter().all(|c| c.by.abs() <= SAME) {
        return Some(n.at);
    }
    let moved = |c: &Chain| c.at + c.dir.perp() * c.by;
    let first = lines.first()?;
    let cross = lines.iter().skip(1).find(|c| c.dir.cross(first.dir).abs() > 1e-6);
    let p = match cross {
        Some(c) => line_line_infinite(moved(first), moved(first) + first.dir, moved(c), moved(c) + c.dir)?.0,
        None => n.at + first.dir.perp() * first.by,
    };
    let on = |c: &&Chain| (p - moved(c)).cross(c.dir).abs() < ENDPOINT_TOL / 2.0;
    // Two walls that meet at a sharp angle would run away from the corner they have.
    let far = lines.iter().map(|c| c.by.abs()).fold(0.0, f64::max) * 8.0;
    (p.is_finite() && lines.iter().all(on) && p.dist(n.at) <= far).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(walls: &[[f64; 4]]) -> ArchModel {
        let mut m = ArchModel::default();
        for [a, b, c, d] in walls {
            m.push_wall(Wall::new(Vec2::new(*a, *b), Vec2::new(*c, *d), 0.2));
        }
        m
    }

    fn shift(m: &ArchModel, want: &[(u32, f64)]) -> Shifted {
        shift_walls(m, &want.iter().map(|(i, v)| (ArchId(*i), *v)).collect())
    }

    fn ends(s: &Shifted, id: u32) -> [f64; 4] {
        let (a, b) = s.ends[&ArchId(id)];
        [a.x, a.y, b.x, b.y].map(|v| (v * 1e9).round() / 1e9)
    }

    const HOUSE: [[f64; 4]; 4] = [[0.0, 0.0, 6.0, 0.0], [6.0, 0.0, 6.0, 4.0], [6.0, 4.0, 0.0, 4.0], [0.0, 4.0, 0.0, 0.0]];

    #[test]
    fn a_house_gets_smaller_and_what_ends_on_it_follows() {
        let mut walls = HOUSE.to_vec();
        walls.push([3.0, 0.0, 3.0, 4.0]);
        let m = model(&walls);
        let s = shift(&m, &[(0, 0.1), (1, 0.1), (2, 0.1), (3, 0.1)]);
        assert!(s.kept.is_empty());
        assert_eq!(ends(&s, 0), [0.1, 0.1, 5.9, 0.1]);
        assert_eq!(ends(&s, 2), [5.9, 3.9, 0.1, 3.9]);
        assert_eq!(ends(&s, 4), [3.0, 0.1, 3.0, 3.9]);
    }

    #[test]
    fn one_wall_takes_the_corners_with_it() {
        let s = shift(&model(&HOUSE), &[(0, 0.1)]);
        assert_eq!((ends(&s, 0), ends(&s, 1), ends(&s, 3)), ([0.0, 0.1, 6.0, 0.1], [6.0, 0.1, 6.0, 4.0], [0.0, 4.0, 0.0, 0.1]));
        assert!(!s.ends.contains_key(&ArchId(2)));
    }

    #[test]
    fn walls_in_one_line_go_together_or_not_at_all() {
        let m = model(&[[0.0, 0.0, 4.0, 0.0], [8.0, 0.0, 4.0, 0.0]]);
        // The second one runs the other way: its left is the first one's right.
        let s = shift(&m, &[(0, 0.1), (1, -0.1)]);
        assert_eq!((ends(&s, 0), ends(&s, 1)), ([0.0, 0.1, 4.0, 0.1], [8.0, 0.1, 4.0, 0.1]));
        let s = shift(&m, &[(0, 0.1)]);
        assert_eq!(s, Shifted { ends: BTreeMap::new(), kept: vec![ArchId(0)] });
    }

    #[test]
    fn three_walls_that_would_come_apart_keep_their_lines() {
        // Three walls from one point: moving one of them leaves no point that is on all three.
        let m = model(&[[0.0, 0.0, 4.0, 0.0], [0.0, 0.0, 0.0, 4.0], [0.0, 0.0, -3.0, -3.0]]);
        let s = shift(&m, &[(0, 0.1)]);
        assert_eq!((s.ends.len(), s.kept), (0, vec![ArchId(0)]));
    }

    #[test]
    fn a_curved_wall_holds_what_is_joined_to_it() {
        let mut m = model(&[[0.0, 0.0, 4.0, 0.0], [4.0, 0.0, 8.0, 0.0]]);
        let arc = cadcraft_doc::arch::curve::OvalArc::through(Vec2::new(4.0, 0.0), Vec2::new(6.0, 2.0), Vec2::new(8.0, 0.0)).unwrap();
        assert!(m.walls[1].set_arc(&arc));
        let s = shift(&m, &[(0, 0.1), (1, 0.1)]);
        assert!(s.ends.contains_key(&ArchId(0)) || s.kept.contains(&ArchId(0)), "{s:?}");
        assert!(!s.ends.contains_key(&ArchId(1)) && s.kept.contains(&ArchId(1)), "{s:?}");
        assert!(!s.ends.contains_key(&ArchId(0)), "the straight one would come off the curve: {s:?}");
    }
}
