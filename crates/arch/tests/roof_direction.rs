//! A house has the same roof whichever way round its walls were drawn.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::roof::{build_roof, outer_footprint};
use cadcraft_doc::arch::{Parapet, RoofShape, RoofStyle};
use cadcraft_doc::{ArchModel, Level, Roof, RoofDirective, Wall};
use cadcraft_geom::Vec2;

const RECT: &[(f64, f64)] = &[(0.0, 0.0), (12.0, 0.0), (12.0, 8.0), (0.0, 8.0)];
const SQUARE: &[(f64, f64)] = &[(0.0, 0.0), (8.0, 0.0), (8.0, 8.0), (0.0, 8.0)];
const L: &[(f64, f64)] = &[(0.0, 0.0), (12.0, 0.0), (12.0, 6.0), (6.0, 6.0), (6.0, 11.0), (0.0, 11.0)];
const T: &[(f64, f64)] = &[(0.0, 0.0), (14.0, 0.0), (14.0, 6.0), (10.0, 6.0), (10.0, 11.0), (4.0, 11.0), (4.0, 6.0), (0.0, 6.0)];

/// How the walls of an outline are drawn.
#[derive(Clone, Copy, Debug)]
enum Drawn {
    /// Counter-clockwise, starting at the given corner.
    Left(usize),
    /// Clockwise, starting at the given corner.
    Right(usize),
    /// In order, with every wall whose bit is set drawn from its end to its start.
    Mixed(u32),
}

fn house(outline: &[(f64, f64)], drawn: Drawn) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let p: Vec<Vec2> = outline.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    let n = p.len();
    for i in 0..n {
        let (a, b) = match drawn {
            Drawn::Left(k) => (p[(k + i) % n], p[(k + i + 1) % n]),
            Drawn::Right(k) => (p[(k + 2 * n - i) % n], p[(k + 2 * n - i - 1) % n]),
            Drawn::Mixed(bits) if bits >> i & 1 == 1 => (p[(i + 1) % n], p[i]),
            Drawn::Mixed(_) => (p[i], p[(i + 1) % n]),
        };
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(a, b, 0.2) });
    }
    m
}

const WAYS: [Drawn; 7] =
    [Drawn::Left(1), Drawn::Left(3), Drawn::Right(0), Drawn::Right(2), Drawn::Mixed(0b1), Drawn::Mixed(0b0101_0110), Drawn::Mixed(0b1111_1111)];

type Key = (Vec<[i64; 2]>, [i64; 8]);

/// The planes as a sorted list that does not depend on the order of planes or on the corner a ring starts at.
fn planes(m: &ArchModel, seed: &Roof) -> Result<Vec<Key>, String> {
    let roof = build_roof(m, 0, seed).map_err(|e| format!("{e:?}"))?;
    let um = |v: f64| (v * 1e6).round() as i64;
    let mut out: Vec<Key> = roof
        .planes
        .iter()
        .map(|p| {
            let mut ring: Vec<[i64; 2]> = p.ring.iter().map(|q| [um(q.x), um(q.y)]).collect();
            let first = (0..ring.len()).min_by_key(|i| ring[*i]).unwrap();
            ring.rotate_left(first);
            let [x0, y0, x1, y1] = p.base_edge.map(um);
            let top = p.profile.as_ref().map_or(0, |f| f.points.iter().map(|q| um(q[0]) ^ um(q[1]).rotate_left(20)).fold(0, |a, b| a ^ b));
            (ring, [x0, y0, x1, y1, um(p.slope), um(p.eave_z), p.part as i64, top])
        })
        .collect();
    out.sort();
    Ok(out)
}

fn seed(style: RoofStyle, overhang: f64) -> Roof {
    let parapet = (style == RoofStyle::Flat).then_some(Parapet { height: 0.4, cap: 0.05 });
    let shape = RoofShape { style, parapet, ..Default::default() };
    Roof { pitch_rise: style.default_rise(), overhang, thickness: 0.2, shape, ..Roof::default() }
}

#[test]
fn the_outline_runs_on_the_outer_faces_with_each_wall_on_its_own_edge() {
    for drawn in WAYS.into_iter().chain([Drawn::Left(0)]) {
        let m = house(L, drawn);
        let fp = outer_footprint(&m, 0).unwrap();
        let area: f64 = fp.edges.iter().map(|e| e.a.cross(e.b)).sum::<f64>() / 2.0;
        // 12.2 x 6.2 and 6.2 x 5.0, counter-clockwise.
        assert!((area - (12.2 * 6.2 + 6.2 * 5.0)).abs() < 1e-9, "{drawn:?}: {area}");
        for (e, p) in fp.edges.iter().zip(&fp.outer) {
            assert!(e.a.near(*p, 1e-12));
            let w = m.wall(e.wall).unwrap();
            let off = |p: Vec2| (w.end - w.start).normalized().cross(p - w.start).abs();
            assert!((off(e.a) - 0.1).abs() < 1e-9 && (off(e.b) - 0.1).abs() < 1e-9, "{drawn:?}: {e:?} is not on {:?}", w.id);
        }
    }
}

#[test]
fn every_style_is_the_same_roof_however_the_walls_were_drawn() {
    let mut built = 0;
    for (name, outline) in [("rectangle", RECT), ("square", SQUARE), ("L", L), ("T", T)] {
        for style in RoofStyle::ALL {
            for overhang in [0.0, 0.4, 1.0] {
                let seed = seed(style, overhang);
                let want = planes(&house(outline, Drawn::Left(0)), &seed);
                built += usize::from(want.is_ok());
                for drawn in WAYS {
                    let got = planes(&house(outline, drawn), &seed);
                    assert_eq!(got, want, "{name}, {style:?}, overhang {overhang}, {drawn:?}");
                }
            }
        }
    }
    // Every style stands over the rectangle and the square; an arch is refused over the L and the T.
    assert!(built >= 2 * 3 * RoofStyle::ALL.len() + 2 * 3 * 8, "{built}");
}

/// What the roof does over one wall stays with that wall.
#[test]
fn a_walls_own_roof_end_stays_with_it() {
    for (_, outline) in [("rectangle", RECT), ("L", L), ("T", T)] {
        for directive in [RoofDirective::Gable, RoofDirective::Shed] {
            let on_east = |m: &mut ArchModel| {
                let east = m.walls.iter_mut().find(|w| w.start.x > 11.0 && w.end.x > 11.0).unwrap();
                east.roof_directive = directive;
            };
            let mut plain = house(outline, Drawn::Left(0));
            on_east(&mut plain);
            let want = planes(&plain, &seed(RoofStyle::Hip, 0.4)).unwrap();
            for drawn in WAYS {
                let mut m = house(outline, drawn);
                on_east(&mut m);
                assert_eq!(planes(&m, &seed(RoofStyle::Hip, 0.4)).unwrap(), want, "{directive:?} {drawn:?}");
            }
        }
    }
}

/// The corners of the walls themselves: the four of a house fill the ring between its faces.
#[test]
fn corners_are_mitred_whichever_ends_meet_there() {
    for (outline, area) in [(RECT, 12.2 * 8.2 - 11.8 * 7.8), (L, (12.2 * 6.2 + 6.2 * 5.0) - (11.8 * 5.8 + 5.8 * 5.0))] {
        for drawn in WAYS.into_iter().chain([Drawn::Left(0)]) {
            let shapes = cadcraft_arch::join::solve_joins(&house(outline, drawn));
            let all: f64 = shapes.iter().map(|s| cadcraft_arch::join::polygon_area(&s.polygon)).sum();
            assert!((all - area).abs() < 1e-9, "{drawn:?}: {all} not {area}");
            for (i, s) in shapes.iter().enumerate() {
                // Each mitre is a corner that two walls share.
                for p in &s.polygon {
                    assert!(shapes.iter().enumerate().any(|(j, o)| j != i && o.polygon.iter().any(|q| q.near(*p, 1e-9))), "{drawn:?}: {p:?}");
                }
            }
        }
    }
}
