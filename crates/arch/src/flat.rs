//! Curved walls as short straight ones.
//!
//! Joins, rooms, roofs, foundations and dimensions are worked out on straight walls. [`flatten`]
//! gives them a model in which every curved wall is a chain of straight facets along its path, and
//! [`Flat`] says which wall each facet belongs to. A model with no curved wall is borrowed as it is.

use std::borrow::Cow;
use std::collections::BTreeMap;

use cadcraft_doc::{ArchId, ArchModel, JoinKind, Wall};

/// Facet ids start here, far above any id a model gives out.
const FACET_BASE: u32 = 0x8000_0000;

/// The least length of a curved wall's first and last facet, in wall thicknesses.
const END_FACET: f64 = 1.5;

/// One facet of a curved wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facet {
    /// The curved wall.
    pub wall: ArchId,
    /// Its place in the wall's chain, from the wall's start.
    pub index: usize,
    /// Facets in the chain.
    pub of: usize,
    /// The points of the wall's path it runs between.
    pub steps: (usize, usize),
}

/// The path points a wall's facets run between. The first and last facet are long enough for the
/// wall's thickness to join another wall there; between them each step of the path is a facet.
fn facet_points(w: &Wall, path: &cadcraft_doc::arch::curve::WallPath) -> Vec<usize> {
    let last = path.points().len() - 1;
    let k = ((w.thickness * END_FACET / path.step()).ceil().max(1.0) as usize).min((last / 3).max(1));
    let mut at = vec![0];
    at.extend(k..=last - k);
    at.push(last);
    at.dedup();
    at
}

/// A model with only straight walls, and where its facets come from.
pub struct Flat<'a> {
    pub model: Cow<'a, ArchModel>,
    pub facets: BTreeMap<ArchId, Facet>,
}

impl Flat<'_> {
    /// The wall `id` stands for: a facet's curved wall, or `id` itself.
    pub fn wall_of(&self, id: ArchId) -> ArchId {
        self.facets.get(&id).map_or(id, |f| f.wall)
    }
}

/// Whether any wall of `model` is curved.
pub fn has_curves(model: &ArchModel) -> bool {
    model.walls.iter().any(Wall::is_curved)
}

/// `model` with each curved wall replaced, in place, by its facets. Openings keep naming the curved
/// wall: read them from the original model.
pub fn flatten(model: &ArchModel) -> Flat<'_> {
    let mut facets = BTreeMap::new();
    if !has_curves(model) {
        return Flat { model: Cow::Borrowed(model), facets };
    }
    let mut walls = Vec::with_capacity(model.walls.len() * 4);
    let mut next = FACET_BASE;
    for w in &model.walls {
        let Some(path) = w.path().filter(|p| p.is_curved()) else {
            // A curve that cannot be followed (an end that is not finite, two ends in one place) goes
            // too: the result never has a curved wall, or solving it would flatten it again, for ever.
            walls.push(Wall { curve: None, ..w.clone() });
            continue;
        };
        let pts = path.points();
        let at = facet_points(w, &path);
        let of = at.len() - 1;
        for (index, pair) in at.windows(2).enumerate() {
            let [i, j] = *pair else { continue };
            let (Some(a), Some(b)) = (pts.get(i), pts.get(j)) else { continue };
            let id = ArchId(next);
            next = next.wrapping_add(1).max(FACET_BASE);
            facets.insert(id, Facet { wall: w.id, index, of, steps: (i, j) });
            walls.push(Wall {
                id,
                start: *a,
                end: *b,
                curve: None,
                join_start: if index == 0 { w.join_start } else { JoinKind::Auto },
                join_end: if index + 1 == of { w.join_end } else { JoinKind::Auto },
                ..w.clone()
            });
        }
    }
    rest_on_curves(model, &mut walls);
    let mut flat = model.clone();
    flat.walls = walls;
    Flat { model: Cow::Owned(flat), facets }
}

/// How near a curved wall's centre line a wall's end must be to stand on it, in metres.
const REST_REACH: f64 = 0.01;

/// Move the ends of straight walls that stop part way along a curved wall onto its facets. The
/// curve and its facets are up to a couple of millimetres apart, and a facet's own ends are no
/// place for a T join, so such an end goes a hundredth of the facet in from them.
fn rest_on_curves(model: &ArchModel, walls: &mut [Wall]) {
    let paths: Vec<_> = model.walls.iter().filter(|w| w.is_curved()).filter_map(|w| w.path().map(|p| (facet_points(w, &p), p))).collect();
    let onto = |p: cadcraft_geom::Vec2| {
        paths.iter().find_map(|(at, path)| {
            let (u, n) = path.project(p);
            if n.abs() > REST_REACH || u < REST_REACH || u > path.length() - REST_REACH {
                return None;
            }
            let i = at.partition_point(|i| *i as f64 * path.step() <= u).clamp(1, at.len() - 1);
            let (i, j) = (*at.get(i - 1)?, *at.get(i)?);
            let (a, b) = (*path.points().get(i)?, *path.points().get(j)?);
            Some(a + (b - a) * ((u / path.step() - i as f64) / (j - i) as f64).clamp(0.01, 0.99))
        })
    };
    for w in walls.iter_mut().filter(|w| w.id.0 < FACET_BASE) {
        w.start = onto(w.start).unwrap_or(w.start);
        w.end = onto(w.end).unwrap_or(w.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::join::{End, Join, solve_joins};
    use cadcraft_doc::arch::curve::OvalArc;
    use cadcraft_geom::Vec2;

    fn v(x: f64, y: f64) -> Vec2 {
        Vec2::new(x, y)
    }

    /// A 4 x 3 room whose top wall is a half circle bow of radius 2.
    fn bowed() -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(v(0.0, 0.0), v(4.0, 0.0), 0.2));
        m.push_wall(Wall::new(v(4.0, 0.0), v(4.0, 3.0), 0.2));
        let mut bow = Wall::new(v(4.0, 3.0), v(0.0, 3.0), 0.2);
        assert!(bow.set_arc(&OvalArc::through(v(4.0, 3.0), v(2.0, 5.0), v(0.0, 3.0)).unwrap()));
        m.push_wall(bow);
        m.push_wall(Wall::new(v(0.0, 3.0), v(0.0, 0.0), 0.2));
        m
    }

    #[test]
    fn a_curve_that_cannot_be_followed_is_dropped_and_solving_it_ends() {
        let curve = cadcraft_doc::arch::curve::OvalArc::through(Vec2::ZERO, Vec2::new(1.0, 1.0), Vec2::new(2.0, 0.0)).and_then(|a| a.to_curve());
        assert!(curve.is_some());
        for (start, end) in [(Vec2::ZERO, Vec2::ZERO), (Vec2::new(f64::NAN, 0.0), Vec2::new(2.0, 0.0)), (Vec2::ZERO, Vec2::new(f64::INFINITY, 0.0))] {
            let mut m = ArchModel::default();
            m.push_wall(Wall { start, end, curve, ..Wall::default() });
            m.push_wall(Wall { start: Vec2::new(0.0, 0.0), end: Vec2::new(0.0, 4.0), ..Wall::default() });
            assert!(!has_curves(&flatten(&m).model), "{start:?} {end:?}");
            let shapes = crate::join::solve_joins(&m);
            assert!(shapes.iter().any(|s| s.id == m.walls[1].id), "{start:?} {end:?}: the sound wall is still solved");
        }
    }

    #[test]
    fn a_straight_model_is_borrowed() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(v(0.0, 0.0), v(4.0, 0.0), 0.2));
        let flat = flatten(&m);
        assert!(matches!(flat.model, Cow::Borrowed(_)) && flat.facets.is_empty());
    }

    #[test]
    fn a_curved_wall_solves_to_one_ring_that_meets_its_neighbours() {
        let m = bowed();
        let shapes = solve_joins(&m);
        assert_eq!(shapes.iter().map(|s| s.id).collect::<Vec<_>>(), m.walls.iter().map(|w| w.id).collect::<Vec<_>>());
        let bow = &shapes[2];
        assert!(bow.centre.0.near(v(4.0, 3.0), 1e-9) && bow.centre.1.near(v(0.0, 3.0), 1e-9));
        // Half a ring between the radii 1.9 and 2.1.
        let area = crate::join::polygon_area(&bow.polygon);
        assert!((area - std::f64::consts::PI * 0.5 * (2.1f64.powi(2) - 1.9f64.powi(2))).abs() < 0.02, "{area}");
        for p in &bow.polygon {
            let r = p.dist(v(2.0, 3.0));
            assert!((1.89..=2.12).contains(&r), "{p:?} is {r} out");
        }
        assert!(
            bow.joins.iter().any(|j| matches!(j, Join::L(End::Start))) && bow.joins.iter().any(|j| matches!(j, Join::L(End::End))),
            "{:?}",
            bow.joins
        );
        // The corners are shared with the side walls.
        for side in [&shapes[1], &shapes[3]] {
            let shared = side.polygon.iter().filter(|p| bow.polygon.iter().any(|q| q.dist(**p) < 1e-6)).count();
            assert_eq!(shared, 2);
        }
    }

    #[test]
    fn rooms_roofs_and_foundations_follow_the_curve() {
        let m = bowed();
        let half_disc = |r: f64| std::f64::consts::PI * r * r / 2.0;
        let rooms = crate::room::detect_rooms_at_level(&m, 0);
        assert_eq!(rooms.len(), 1, "{:?}", rooms.iter().map(|r| (r.interior_area, r.polygon.len(), r.polygon.first().copied())).collect::<Vec<_>>());
        let want = 3.8 * 2.9 + half_disc(1.9);
        assert!((rooms[0].interior_area - want).abs() < 0.05, "{} for {want}", rooms[0].interior_area);
        let bow = m.walls[2].id;
        let fp = crate::roof::outer_footprint(&m, 0).expect("a footprint");
        assert!(fp.edges.iter().filter(|e| e.wall == bow).count() > 20 && fp.edges.iter().all(|e| m.wall(e.wall).is_some()));
        let roof = crate::roof::build_roof(&m, 0, &cadcraft_doc::arch::Roof::default()).expect("a roof");
        assert!(roof.planes.iter().all(|p| p.eave_wall.is_none_or(|w| m.wall(w).is_some())));
        let covered: f64 = roof.planes.iter().map(|p| p.projected_area).sum();
        assert!((covered - (5.0 * 3.5 + half_disc(2.5))).abs() < 0.2, "{covered}");
        assert!(crate::foundation::foundation_walls(&m, 0).iter().filter(|f| f.wall == bow).count() > 20);
    }

    #[test]
    fn a_bay_past_a_half_circle_joins_and_is_roofed() {
        // A tight bay on a thick wall: 2 m across, reaching 1.4 m out.
        let mut m = ArchModel::default();
        for (a, b) in [
            (v(0.0, 0.0), v(2.0, 0.0)),
            (v(4.0, 0.0), v(6.0, 0.0)),
            (v(6.0, 0.0), v(6.0, 5.0)),
            (v(6.0, 5.0), v(0.0, 5.0)),
            (v(0.0, 5.0), v(0.0, 0.0)),
        ] {
            m.push_wall(Wall::new(a, b, 0.3));
        }
        let mut bay = Wall::new(v(2.0, 0.0), v(4.0, 0.0), 0.3);
        assert!(bay.set_arc(&OvalArc::through(v(2.0, 0.0), v(3.0, -1.4), v(4.0, 0.0)).unwrap()));
        let path = bay.path().unwrap();
        let id = m.push_wall(bay);
        let shapes = solve_joins(&m);
        let bay = shapes.iter().find(|s| s.id == id).unwrap();
        assert_eq!(bay.joins, vec![Join::L(End::Start), Join::L(End::End)]);
        for p in &bay.polygon {
            let (u, n) = path.project(*p);
            assert!((n.abs() - 0.15).abs() < 0.01 || u < 0.3 || u > path.length() - 0.3, "{p:?} is {n} off the curve");
        }
        assert_eq!(crate::room::detect_rooms_at_level(&m, 0).len(), 1);
        assert!(crate::roof::build_roof(&m, 0, &cadcraft_doc::arch::Roof::default()).is_ok());
    }

    #[test]
    fn a_wall_may_end_on_a_curved_one() {
        let mut m = bowed();
        m.push_wall(Wall::new(v(2.0, 0.0), v(2.0, 5.0), 0.1));
        let shapes = solve_joins(&m);
        let stem = shapes.last().unwrap();
        assert_eq!(stem.centre, (v(2.0, 0.0), v(2.0, 5.0)));
        assert!(stem.joins.contains(&Join::T(End::End)), "{:?}", stem.joins);
        let top = stem.polygon.iter().map(|p| p.y).fold(0.0, f64::max);
        assert!((top - 4.9).abs() < 0.01, "it stops at the inside face: {top}");
    }
}
