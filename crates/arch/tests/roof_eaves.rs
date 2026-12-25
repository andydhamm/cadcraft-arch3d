//! Walls with an overhang or an eave height of their own.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::ceiling::underside_z_of;
use cadcraft_arch::roof::{RoofError, build_roof, build_roof_or_plain};
use cadcraft_doc::arch::{Parapet, RoofShape, RoofStyle};
use cadcraft_doc::{ArchModel, Level, Roof, RoofDirective, RoofEdgeKind, RoofPlane, Wall};
use cadcraft_geom::{Vec2, point_in_polygon};

fn house(outline: &[(f64, f64)]) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let p: Vec<Vec2> = outline.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    for i in 0..p.len() {
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(p[i], p[(i + 1) % p.len()], 0.2) });
    }
    m
}

/// Outer faces 10 x 8.
const RECT: &[(f64, f64)] = &[(0.1, 0.1), (9.9, 0.1), (9.9, 7.9), (0.1, 7.9)];
const L: &[(f64, f64)] = &[(0.0, 0.0), (12.0, 0.0), (12.0, 6.0), (6.0, 6.0), (6.0, 11.0), (0.0, 11.0)];

fn seed(style: RoofStyle, overhang: f64) -> Roof {
    Roof { pitch_rise: 6.0, overhang, thickness: 0.2, shape: RoofShape { style, ..Default::default() }, ..Roof::default() }
}

fn heights(planes: &[RoofPlane], p: Vec2) -> Vec<f64> {
    planes.iter().filter(|q| point_in_polygon(&q.ring, p)).filter_map(|q| underside_z_of(q, p)).collect()
}

/// The planes cover the outline `lo`..`hi` once, and meet without a step wherever two of them touch.
fn sound(roof: &Roof, lo: Vec2, hi: Vec2) {
    let h = 0.0731;
    let (mut x, mut last) = (lo.x + 0.011, None::<Vec<f64>>);
    while x < hi.x {
        let mut y = lo.y + 0.013;
        while y < hi.y {
            let z = heights(&roof.planes, Vec2::new(x, y));
            assert!(z.len() <= 1, "{} planes over {x}, {y}", z.len());
            if let (Some(a), Some(b)) = (last.as_ref().and_then(|l| l.first()), z.first()) {
                assert!((a - b).abs() < h * 1.01, "a step at {x}, {y}: {a} {b}");
            }
            last = Some(z);
            y += h;
        }
        last = None;
        x += h;
    }
}

fn area(roof: &Roof) -> f64 {
    roof.planes.iter().map(|p| p.projected_area).sum()
}

#[test]
fn every_wall_has_its_own_overhang() {
    let mut m = house(RECT);
    for (w, o) in m.walls.iter_mut().zip([1.0, 0.2, 0.5, 0.0]) {
        w.roof_overhang = Some(o);
    }
    let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.4)).unwrap();
    assert!((area(&roof) - (10.0 + 0.2) * (8.0 + 1.5)).abs() < 1e-6, "{}", area(&roof));
    sound(&roof, Vec2::new(0.0, -1.0), Vec2::new(10.2, 8.5));
    // Every slope is where it is without: 2.4 over its wall's face, 6/12 up. The ridge stays at y = 4.
    for (p, z) in [((5.0, 0.0), 2.4), ((5.0, 8.0), 2.4), ((5.0, -1.0 + 1e-6), 1.9), ((0.001, 4.0), 2.4), ((5.0, 3.999), 4.4)] {
        let got = heights(&roof.planes, Vec2::new(p.0, p.1));
        assert!(got.len() == 1 && (got[0] - z).abs() < 1e-3, "{p:?}: {got:?} not {z}");
    }
    let ridge: Vec<_> = roof.edges.iter().filter(|e| e.kind == RoofEdgeKind::Ridge).collect();
    assert!(ridge.len() == 1 && (ridge[0].a.y - 4.0).abs() < 1e-6 && (ridge[0].za - 4.4).abs() < 1e-6, "{ridge:?}");
}

#[test]
fn a_higher_eave_moves_the_ridge_towards_its_wall() {
    let mut m = house(RECT);
    m.walls[0].eave_height = Some(3.4);
    let roof = build_roof(&m, 0, &seed(RoofStyle::Gable, 0.3)).unwrap();
    assert!((area(&roof) - 10.6 * 8.6).abs() < 1e-6);
    sound(&roof, Vec2::new(-0.3, -0.3), Vec2::new(10.3, 8.3));
    // 3.4 + y/2 meets 2.4 + (8 - y)/2 at y = 3, at 4.9.
    let ridge = roof.edges.iter().find(|e| e.kind == RoofEdgeKind::Ridge).unwrap();
    assert!((ridge.a.y - 3.0).abs() < 1e-6 && (ridge.za - 4.9).abs() < 1e-6, "{ridge:?}");
    assert!((ridge.a.dist(ridge.b) - 10.6).abs() < 1e-6);
    // Its own pitch counts too: 12/12 from 3.4 meets 2.4 + (8 - y)/2 at y = 2.
    m.walls[0].roof_pitch = Some(12.0);
    let roof = build_roof(&m, 0, &seed(RoofStyle::Gable, 0.3)).unwrap();
    let ridge = roof.edges.iter().find(|e| e.kind == RoofEdgeKind::Ridge).unwrap();
    assert!((ridge.a.y - 2.0).abs() < 1e-6 && (ridge.za - 5.4).abs() < 1e-6, "{ridge:?}");
    sound(&roof, Vec2::new(-0.3, -0.3), Vec2::new(10.3, 8.3));
}

#[test]
fn a_hip_with_one_high_eave_over_an_l() {
    let mut m = house(L);
    m.walls[5].eave_height = Some(3.0);
    m.walls[1].roof_overhang = Some(0.9);
    let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.4)).unwrap();
    let whole = 13.5 * 7.0 + 7.0 * 5.0;
    assert!((area(&roof) - whole).abs() < 1e-6, "{} not {whole}", area(&roof));
    sound(&roof, Vec2::new(-0.5, -0.5), Vec2::new(13.0, 11.5));
    assert!((heights(&roof.planes, Vec2::new(-0.0999, 5.0))[0] - 3.0).abs() < 1e-3);
}

#[test]
fn sheds_and_flat_roofs_take_them_too() {
    let mut m = house(RECT);
    m.walls[0].eave_height = Some(3.0);
    m.walls[2].roof_overhang = Some(1.5);
    let roof = build_roof(&m, 0, &seed(RoofStyle::Shed, 0.5)).unwrap();
    assert!((area(&roof) - 11.0 * 10.0).abs() < 1e-6);
    assert!((heights(&roof.planes, Vec2::new(5.0, 1e-9))[0] - 3.0).abs() < 1e-6);
    let mut flat = seed(RoofStyle::Flat, 0.0);
    flat.shape.parapet = Some(Parapet { height: 0.4, cap: 0.0 });
    m.walls[2].roof_overhang = None;
    let roof = build_roof(&m, 0, &flat).unwrap();
    assert!(roof.planes.iter().all(|p| (p.eave_z - 3.0).abs() < 1e-9));
}

#[test]
fn what_does_not_fit_is_refused_and_a_rebuild_goes_on_without() {
    let mut m = house(RECT);
    m.walls[0].roof_overhang = Some(1.0);
    for style in [RoofStyle::Gambrel, RoofStyle::Arched, RoofStyle::DutchGable] {
        assert!(matches!(build_roof(&m, 0, &seed(style, 0.4)), Err(RoofError::Shape(_))), "{style:?}");
        assert!(build_roof_or_plain(&m, 0, &seed(style, 0.4)).is_ok(), "{style:?}");
    }
    m.walls[0].roof_overhang = None;
    m.walls[0].eave_height = Some(3.0);
    m.walls[0].roof_pitch = Some(0.0);
    assert!(matches!(build_roof(&m, 0, &seed(RoofStyle::Hip, 0.4)), Err(RoofError::Shape(_))));
    assert!(build_roof_or_plain(&m, 0, &seed(RoofStyle::Hip, 0.4)).is_ok());
    // Values that say nothing count as none, and one equal to the roof's own changes nothing.
    let plain = build_roof(&house(RECT), 0, &seed(RoofStyle::Hip, 0.4)).unwrap();
    for (o, e) in [(Some(f64::NAN), None), (Some(-1.0), Some(f64::INFINITY)), (Some(0.4), Some(2.4))] {
        let mut m = house(RECT);
        (m.walls[1].roof_overhang, m.walls[1].eave_height) = (o, e);
        assert_eq!(build_roof(&m, 0, &seed(RoofStyle::Hip, 0.4)).unwrap(), plain);
    }
}

/// The gable wall's own overhang is the roof's reach over it.
#[test]
fn a_gable_reaches_out_by_its_own_wall() {
    let mut m = house(RECT);
    m.walls[1].roof_directive = RoofDirective::Gable;
    m.walls[1].roof_overhang = Some(1.2);
    let roof = build_roof(&m, 0, &seed(RoofStyle::Hip, 0.3)).unwrap();
    assert!((area(&roof) - 11.5 * 8.6).abs() < 1e-6, "{}", area(&roof));
    sound(&roof, Vec2::new(-0.3, -0.3), Vec2::new(11.2, 8.3));
}
