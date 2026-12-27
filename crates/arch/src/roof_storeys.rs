//! The part of a level that a roof goes over: what no higher storey stands on.
//!
//! The roof ends at the walls of the higher storey. Over such an edge it has neither an eave nor an overhang, and no
//! plane rises from it, so the planes of the other edges run up against the wall.

use crate::roof::{Footprint, FootprintEdge, RoofError, outer_footprints};
use crate::roof_shape::clean;
use cadcraft_doc::ArchModel;
use cadcraft_geom::bool2d::{BoolOp, boolean_regions};
use cadcraft_geom::{Polyline, Vec2, point_in_polygon};

/// A strip beside a higher storey that is narrower than twice this gets no roof: its wall stands a little inside the
/// one under it (metres).
const STRIP: f64 = 0.15;
/// Points this close are one (metres).
const SAME: f64 = 1e-5;
/// The least overhang where an eave goes on in line with the wall of a higher storey, so that the two stay apart.
const STEP: f64 = 1e-3;

type Rings = Vec<Vec<Vec2>>;

fn combine(a: &[Vec<Vec2>], b: &[Vec<Vec2>], op: BoolOp) -> Result<Rings, RoofError> {
    let lines = |rings: &[Vec<Vec2>]| -> Vec<Polyline> { rings.iter().map(|r| Polyline::from_points(r, true)).collect() };
    let out = boolean_regions(&lines(a), &lines(b), op).map_err(|_| RoofError::BadFootprint)?;
    Ok(out.iter().map(|l| clean(l.vertices.iter().map(|v| v.p).collect())).filter(|r: &Vec<Vec2>| !r.is_empty()).collect())
}

/// The outlines among `rings`, each with its holes.
fn regions(rings: Rings) -> Vec<(Vec<Vec2>, Rings)> {
    let inside = |i: usize| -> usize {
        let Some(p) = rings.get(i).and_then(|r| Some((*r.first()? + *r.get(1)?) / 2.0)) else { return 0 };
        rings.iter().enumerate().filter(|(j, r)| *j != i && point_in_polygon(r, p)).count()
    };
    let depth: Vec<usize> = (0..rings.len()).map(inside).collect();
    let holds = |outer: &[Vec2], hole: &[Vec2]| hole.first().zip(hole.get(1)).is_some_and(|(a, b)| point_in_polygon(outer, (*a + *b) / 2.0));
    let outlines = rings.iter().zip(&depth).filter(|(_, d)| *d % 2 == 0);
    outlines
        .map(|(outer, _)| {
            let holes = rings.iter().zip(&depth).filter(|(h, d)| *d % 2 == 1 && holds(outer, h)).map(|(h, _)| h.clone());
            (outer.clone(), holes.collect())
        })
        .collect()
}

/// `rings` moved outwards by `by`.
fn grown(rings: Rings, by: f64) -> Result<Vec<Rings>, RoofError> {
    regions(rings)
        .into_iter()
        .map(|(outer, holes)| {
            let wide = cadcraft_geom::outset(&outer, &holes, by).map_err(|_| RoofError::Skeleton)?;
            Ok(std::iter::once(wide.outer).chain(wide.holes).collect())
        })
        .collect()
}

/// What of `buildings`, the outlines of `level`, lies under no higher storey, the largest part first.
///
/// # Errors
/// [`RoofError::Covered`] when nothing does.
pub(crate) fn open_parts(model: &ArchModel, level: u32, buildings: Vec<Footprint>) -> Result<Vec<Footprint>, RoofError> {
    let height = |i: u32| model.levels.iter().find(|l| l.index == i).map(|l| l.elevation).filter(|z| z.is_finite());
    let Some(here) = height(level) else { return Ok(buildings) };
    let higher = model.levels.iter().filter(|l| l.elevation.is_finite() && l.elevation > here + 1e-6);
    let storeys: Vec<Footprint> = higher.flat_map(|l| outer_footprints(model, l.index)).collect();
    if storeys.is_empty() || buildings.is_empty() {
        return Ok(buildings);
    }
    let mut out = Vec::new();
    for fp in buildings {
        let mut over = Vec::new();
        for s in &storeys {
            let shared = combine(&[fp.outer.clone()], &[s.outer.clone()], BoolOp::Intersect)?;
            if shared.iter().map(|r| crate::poly::ring_area(r).abs()).sum::<f64>() > 1e-3 {
                over.push(s);
            }
        }
        if over.is_empty() { out.push(fp) } else { out.extend(beside(&fp, &over)?) }
    }
    if out.is_empty() {
        return Err(RoofError::Covered);
    }
    let area = |fp: &Footprint| crate::poly::ring_area(&fp.outer).abs();
    out.sort_by(|a, b| area(b).total_cmp(&area(a)));
    Ok(out)
}

/// `fp` without what lies under `storeys` and without the strips beside them.
fn beside(fp: &Footprint, storeys: &[&Footprint]) -> Result<Vec<Footprint>, RoofError> {
    let (mut open, mut wide) = (vec![fp.outer.clone()], vec![fp.outer.clone()]);
    for s in storeys {
        open = combine(&open, &[s.outer.clone()], BoolOp::Subtract)?;
        for more in grown(vec![s.outer.clone()], 2.0 * STRIP)? {
            wide = combine(&wide, &more, BoolOp::Subtract)?;
        }
    }
    let mut out = Vec::new();
    for part in grown(wide, 2.0 * STRIP)? {
        for (outer, holes) in regions(combine(&open, &part, BoolOp::Intersect)?) {
            let edges = attributed(&crate::poly::ensure_ccw(&outer), fp, storeys);
            if edges.len() >= 3 && edges.iter().any(|e| !e.against) {
                out.push(Footprint { outer: edges.iter().map(|e| e.a).collect(), edges, holes, ..Default::default() });
            }
        }
    }
    Ok(out)
}

/// The sides of `ring`, each with the wall of `fp` it lies along or that of the storey it ends at.
fn attributed(ring: &[Vec2], fp: &Footprint, storeys: &[&Footprint]) -> Vec<FootprintEdge> {
    let near = |e: &FootprintEdge, p: Vec2| crate::poly::point_segment_dist(p, e.a, e.b);
    let corners: Vec<Vec2> = std::iter::once(fp).chain(storeys.iter().copied()).flat_map(|f| f.outer.iter().copied()).collect();
    let mut out: Vec<FootprintEdge> = Vec::new();
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        // A side can go on from the one wall to the other.
        let mut stops = vec![*a, *b];
        stops.extend(corners.iter().filter(|c| c.dist(*a) > SAME && c.dist(*b) > SAME && crate::poly::point_segment_dist(**c, *a, *b) < SAME));
        stops.sort_by(|p, q| p.dist(*a).total_cmp(&q.dist(*a)));
        for (p, q) in stops.iter().zip(stops.iter().skip(1)).filter(|(p, q)| p.dist(**q) > SAME) {
            let mid = (*p + *q) / 2.0;
            let own = fp.edges.iter().find(|e| near(e, mid) < SAME);
            let other = || {
                let edges = storeys.iter().flat_map(|s| &s.edges);
                edges.min_by(|e, f| near(e, mid).total_cmp(&near(f, mid)))
            };
            if let Some(e) = own.or_else(other) {
                out.push(FootprintEdge { against: own.is_none(), ..FootprintEdge::new(e.wall, *p, *q) });
            }
        }
    }
    crate::roof::merge_straight(&mut out, Vec2::ZERO);
    out
}

/// `fp` with every eave moved out by its distance in `by`, the edges at a higher storey staying where they are. Where
/// an eave goes on in line with such an edge, a short side across joins the two.
pub(crate) fn moved_out(fp: &Footprint, by: &[f64]) -> Result<Footprint, RoofError> {
    let n = fp.edges.len();
    let straight = |i: usize| {
        let (e, f) = (fp.edges.get(i)?, fp.edges.get((i + 1) % n)?);
        let (d, g) = ((e.b - e.a).normalized(), (f.b - f.a).normalized());
        Some(d.cross(g).abs() < 1e-9 && d.dot(g) > 0.0)
    };
    let in_line = |i: usize| straight(i) == Some(true) || straight((i + n - 1) % n) == Some(true);
    let line = |i: usize| -> Option<(Vec2, Vec2)> {
        let (e, by) = (fp.edges.get(i)?, by.get(i)?);
        let dir = (e.b - e.a).normalized();
        let out = if e.against {
            0.0
        } else if in_line(i) {
            by.max(STEP)
        } else {
            *by
        };
        Some((e.a - dir.perp() * out, dir))
    };
    let mut edges: Vec<FootprintEdge> = Vec::with_capacity(n);
    let mut from: Vec<Vec2> = Vec::with_capacity(n);
    for i in 0..n {
        let before = (i + n - 1) % n;
        let ((p, d), (q, g), edge, last) = line(before)
            .zip(line(i))
            .zip(fp.edges.get(i))
            .zip(fp.edges.get(before))
            .map(|(((l, m), e), f)| (l, m, e, f))
            .ok_or(RoofError::BadFootprint)?;
        let turn = d.cross(g);
        if turn.abs() > 1e-9 {
            from.push(p + d * ((q - p).cross(g) / turn));
            edges.push(edge.clone());
            continue;
        }
        let end = p + d * (edge.a - p).dot(d);
        if end.dist(q) > SAME {
            let wall = if edge.against { edge.wall } else { last.wall };
            from.push(end);
            edges.push(FootprintEdge { wall, against: true, ..edge.clone() });
        }
        from.push(q);
        edges.push(edge.clone());
    }
    let m = edges.len();
    for (i, e) in edges.iter_mut().enumerate() {
        (e.a, e.b) = from.get(i).copied().zip(from.get((i + 1) % m).copied()).ok_or(RoofError::BadFootprint)?;
    }
    if !from.iter().all(|p| p.is_finite()) || !crate::poly::is_simple(&from) {
        return Err(RoofError::BadFootprint);
    }
    Ok(Footprint { outer: from, edges, ..fp.clone() })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;
    use crate::roof::{build_roof, build_roof_or_plain};
    use cadcraft_doc::arch::{Level, Parapet, RoofShape, RoofStyle};
    use cadcraft_doc::{Roof, Wall};

    /// Storeys of closed rings of outside walls 0.2 thick, each on its level.
    fn house(storeys: &[(u32, &[(f64, f64)])]) -> ArchModel {
        let mut m = ArchModel {
            levels: (0..3).map(|i| Level { index: i, name: format!("Level {}", i + 1), elevation: 3.0 * f64::from(i), ..Level::default() }).collect(),
            ..ArchModel::default()
        };
        for (level, ring) in storeys {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                m.push_wall(Wall { base_level: *level, exterior: true, height: 2.7, ..Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2) });
            }
        }
        m
    }

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> [(f64, f64); 4] {
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    fn seed(style: RoofStyle, overhang: f64) -> Roof {
        let shape = RoofShape { style, ..RoofShape::default() };
        Roof { level: 0, pitch_rise: style.default_rise(), pitch_run: 12.0, overhang, thickness: 0.2, shape, ..Roof::default() }
    }

    fn area(rings: &[Vec<Vec2>]) -> f64 {
        rings.iter().map(|r| crate::poly::ring_area(r).abs()).sum()
    }

    /// The area the planes cover, and how much of it is inside the storey `ring`.
    fn cover(roof: &Roof, ring: &[(f64, f64)]) -> (f64, f64) {
        let ring: Vec<Vec2> = ring.iter().map(|p| Vec2::new(p.0, p.1)).collect();
        let planes = roof.planes.iter().filter(|p| p.is_covering());
        planes.fold((0.0, 0.0), |(all, inside), p| {
            let shared = combine(&[p.ring.clone()], &[ring.clone()], BoolOp::Intersect).unwrap();
            (all + area(&[p.ring.clone()]), inside + area(&shared))
        })
    }

    #[test]
    fn a_wing_beside_a_higher_storey_is_roofed_up_to_its_wall() {
        let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &rect(0.0, 0.0, 6.0, 8.0))]);
        for overhang in [0.0, 0.5] {
            let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, overhang)).unwrap();
            let (all, inside) = cover(&roof, &rect(-0.1, -0.1, 6.1, 8.1));
            assert!(inside < 1e-6, "{inside} m² in the higher storey");
            let want = (10.1 + overhang - 6.1) * (8.2 + 2.0 * overhang);
            assert!((all - want).abs() < 1e-6, "{all} of {want} m²");
            // The three outside walls of the wing have an eave, the wall of the storey has none.
            let eaves: std::collections::BTreeSet<u32> = roof.planes.iter().filter_map(|p| p.eave_wall).map(|w| w.0).collect();
            assert_eq!(eaves.into_iter().collect::<Vec<_>>(), [0, 1, 2]);
            assert!(roof.planes.iter().all(|p| (p.eave_z - 2.7).abs() < 1e-9));
        }
    }

    #[test]
    fn both_sides_and_the_surroundings_of_a_storey_are_roofed() {
        for (storey, parts) in [(rect(3.0, 0.0, 7.0, 8.0), 2), (rect(3.0, 2.0, 7.0, 6.0), 1), (rect(0.0, 2.0, 4.0, 8.0), 1)] {
            let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &storey)]);
            let outlines = crate::roof::outer_footprints(&m, 0);
            assert_eq!(open_parts(&m, 0, outlines).unwrap().len(), parts, "{storey:?}");
            let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.0)).unwrap();
            let [(x0, y0), _, (x1, y1), _] = storey;
            let (all, inside) = cover(&roof, &rect(x0 - 0.1, y0 - 0.1, x1 + 0.1, y1 + 0.1));
            let want = 10.2 * 8.2 - (x1 - x0 + 0.2) * (y1 - y0 + 0.2);
            assert!(inside < 1e-6 && (all - want).abs() < 1e-6, "{storey:?}: {all} of {want} m², {inside} m² in the storey");
        }
    }

    #[test]
    fn a_storey_on_all_of_the_level_leaves_nothing_to_roof() {
        // The second time its walls stand a little further in: the strip round them is no roof.
        for by in [0.0, 0.05] {
            let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &rect(by, by, 10.0 - by, 8.0 - by))]);
            assert_eq!(build_roof(&m, 0, &seed(RoofStyle::Hip, 0.3)), Err(RoofError::Covered));
            assert!(build_roof(&m, 1, &seed(RoofStyle::Hip, 0.3)).is_ok());
        }
        let m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &rect(0.05, 0.05, 6.0, 7.95))]);
        let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.0)).unwrap();
        assert!((cover(&roof, &rect(0.0, 0.0, 1.0, 1.0)).0 - 4.0 * 8.2).abs() < 1e-6);
    }

    /// The outside wall of the wing goes on in line with that of the storey.
    #[test]
    fn an_eave_in_line_with_the_wall_of_the_storey_ends_at_its_corner() {
        let ell = [(0.0, 0.0), (12.0, 0.0), (12.0, 9.0), (6.0, 9.0), (6.0, 5.0), (0.0, 5.0)];
        let m = house(&[(0, &ell), (1, &rect(0.0, 0.0, 6.0, 5.0))]);
        for overhang in [0.0, 0.4] {
            let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, overhang)).unwrap();
            let (all, inside) = cover(&roof, &rect(-0.1, -0.1, 5.9, 5.1));
            assert!(all > 6.0 * 9.0 && inside < 1e-6, "{all} m², {inside} m² in the storey");
        }
    }

    #[test]
    fn a_storey_beside_the_building_changes_nothing() {
        let own = rect(0.0, 0.0, 10.0, 8.0);
        let (alone, beside) = (house(&[(0, &own)]), house(&[(0, &own), (1, &rect(20.0, 0.0, 26.0, 8.0))]));
        assert_eq!(build_roof(&alone, 0, &seed(RoofStyle::Gable, 0.5)), build_roof(&beside, 0, &seed(RoofStyle::Gable, 0.5)));
    }

    #[test]
    fn no_style_goes_through_the_storey() {
        for storey in [rect(0.0, 0.0, 6.0, 8.0), rect(3.0, 2.0, 7.0, 6.0), rect(0.0, 0.0, 6.0, 5.0)] {
            let mut m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &storey)]);
            let [(x0, y0), _, (x1, y1), _] = storey;
            for own in [None, Some(0.8)] {
                m.walls[1].roof_overhang = own;
                for style in RoofStyle::ALL {
                    for parapet in [None, Some(Parapet { height: 0.4, ..Parapet::default() })] {
                        let mut wish = seed(style, 0.5);
                        wish.shape.parapet = parapet.filter(|_| style == RoofStyle::Flat);
                        let roof = match build_roof(&m, 0, &wish) {
                            Err(e) if e.is_shape() => {
                                build_roof_or_plain(&m, 0, &wish).unwrap_or_else(|e| panic!("{style:?} {storey:?} {own:?}: {e}"))
                            }
                            other => other.unwrap_or_else(|e| panic!("{style:?} {storey:?} {own:?}: {e}")),
                        };
                        let (all, inside) = cover(&roof, &rect(x0 - 0.1, y0 - 0.1, x1 + 0.1, y1 + 0.1));
                        let least = 10.0 * 8.0 - (x1 - x0 + 0.2) * (y1 - y0 + 0.2);
                        assert!(inside < 1e-3 && all > least, "{style:?} {storey:?} {own:?}: {all} m², {inside} m² in the storey");
                    }
                }
            }
        }
    }

    /// The south wall rises into the gable of the wing and is as high as any other under the storey.
    #[test]
    fn a_wall_under_the_storey_does_not_rise_with_the_roof_beside_it() {
        let storeys = [(rect(0.0, 0.0, 6.0, 8.0), vec![(0.0, 6.0)]), (rect(3.0, 0.0, 7.0, 8.0), vec![(3.1, 6.9)])];
        for (storey, bare) in storeys {
            let mut m = house(&[(0, &rect(0.0, 0.0, 10.0, 8.0)), (1, &storey)]);
            let mut roof = build_roof(&m, 0, &seed(RoofStyle::Gable, 0.4)).unwrap();
            roof.id = cadcraft_doc::ArchId(0);
            m.roofs.push(roof);
            let wall = m.walls[0].clone();
            let top = crate::wall_top::roof_top_polyline(&m, &wall, 0.0, 2.7).unwrap();
            assert!(top.iter().any(|p| p.y > 3.0), "{top:?}");
            for (a, b) in bare {
                let within: Vec<&Vec2> = top.iter().filter(|p| p.x > a + 0.2 && p.x < b - 0.2).collect();
                assert!(within.iter().all(|p| (p.y - 2.7).abs() < 1e-9), "{top:?}");
                let at = |x: f64| {
                    let (p, q) = top.iter().zip(top.iter().skip(1)).find(|(p, q)| p.x <= x && x <= q.x && q.x - p.x > 1e-9).unwrap();
                    p.y + (q.y - p.y) * (x - p.x) / (q.x - p.x)
                };
                assert!((at((a + b) / 2.0) - 2.7).abs() < 1e-9 && (at(a + 0.3) - 2.7).abs() < 1e-9, "{top:?}");
            }
        }
    }
}
