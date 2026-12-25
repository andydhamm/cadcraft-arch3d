//! Settings of a roof's style that have to fit the building, and stored curves that are too long.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::ceiling::roof_underside_at;
use cadcraft_arch::roof::{RoofError, build_roof};
use cadcraft_doc::arch::{MAX_ROOF_PROFILE_POINTS, RoofProfile, RoofShape, RoofStyle};
use cadcraft_doc::{ArchModel, Level, Roof, RoofDirective, Wall};
use cadcraft_geom::Vec2;

fn walls(plan: &[(f64, f64)]) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let p: Vec<Vec2> = plan.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    for i in 0..p.len() {
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(p[i], p[(i + 1) % p.len()], 0.2) });
    }
    m
}

fn seed(style: RoofStyle, overhang: f64) -> Roof {
    let shape = RoofShape { style, ..Default::default() };
    Roof { pitch_rise: style.default_rise(), overhang, thickness: 0.2, shape, ..Roof::default() }
}

const HOUSE: &[(f64, f64)] = &[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)];
const T: &[(f64, f64)] = &[(0.0, 0.0), (14.0, 0.0), (14.0, 6.0), (10.0, 6.0), (10.0, 11.0), (4.0, 11.0), (4.0, 6.0), (0.0, 6.0)];

/// The slopes beside the end slope have to close over it: they do on a hip's end, not on its eave.
#[test]
fn a_dutch_gable_is_refused_where_nothing_closes_over_it() {
    use RoofDirective as D;
    let with = |plan: &[(f64, f64)], ends: &[(usize, D)]| {
        let mut m = walls(plan);
        ends.iter().for_each(|(w, d)| m.walls[*w].roof_directive = *d);
        build_roof(&m, 0, &seed(RoofStyle::Hip, 0.0))
    };
    let refused = |r: Result<Roof, RoofError>| matches!(r, Err(RoofError::Shape(_)));
    assert!(refused(with(HOUSE, &[(0, D::DutchGable), (1, D::Gable), (3, D::Gable)])), "the eave wall of a gable house");
    assert!(refused(with(HOUSE, &[(0, D::DutchGable), (1, D::Gable), (2, D::Gable), (3, D::Gable)])), "between gables");
    assert!(refused(with(T, &[(0, D::DutchGable)])), "the long back wall of a T");
    let ends = with(HOUSE, &[(1, D::DutchGable), (3, D::DutchGable)]).unwrap();
    assert_eq!(ends.planes.len(), 4);
    assert!(with(T, &[(4, D::DutchGable)]).is_ok(), "the end of the stem");
}

#[test]
fn the_usual_arch_fits_any_overhang() {
    for width in [3.0, 4.0, 5.0, 6.0, 7.4, 8.0, 12.0] {
        for overhang in [0.0, 0.3, 0.5, 1.0] {
            let mut m = walls(&[(0.0, 0.0), (14.0, 0.0), (14.0, width), (0.0, width)]);
            let roof = build_roof(&m, 0, &seed(RoofStyle::Arched, overhang)).unwrap_or_else(|e| panic!("{width} wide, {overhang} out: {e}"));
            m.push_roof(roof);
            let crown = roof_underside_at(&m, 0, Vec2::new(7.0, width / 2.0)).unwrap() - 2.4;
            assert!(crown > 0.1 * width && crown <= 0.3 * width + 0.07, "{width} wide, {overhang} out: {crown}");
        }
    }
    // Where it fitted before it is as it was.
    let mut m = walls(HOUSE);
    m.push_roof(build_roof(&m, 0, &seed(RoofStyle::Arched, 0.3)).unwrap());
    assert!((roof_underside_at(&m, 0, Vec2::new(5.0, 4.0)).unwrap() - 2.4 - 0.6 * 4.1).abs() < 1e-9);
}

#[test]
fn the_rise_scales_a_roof_drawn_through_points() {
    let shape = RoofShape { style: RoofStyle::Curved, through: vec![[0.0, 0.0], [2.0, 1.5], [4.0, 1.8]], ..Default::default() };
    let at = |rise: Option<f64>, y: f64| {
        let mut m = walls(HOUSE);
        let roof = Roof { shape: RoofShape { rise, ..shape.clone() }, ..seed(RoofStyle::Curved, 0.0) };
        m.push_roof(build_roof(&m, 0, &roof).unwrap());
        roof_underside_at(&m, 0, Vec2::new(5.0, y)).unwrap() - 2.4
    };
    assert!((at(None, 4.0) - 1.8).abs() < 1e-9);
    assert!((at(Some(3.6), 4.0) - 3.6).abs() < 1e-9);
    assert!((at(Some(3.6), 1.5) - 2.0 * at(None, 1.5)).abs() < 1e-9, "the whole curve, not only the crown");
}

#[test]
fn a_stored_curve_has_an_end() {
    let points = |n: usize| RoofProfile { points: (0..n).map(|i| [i as f64 * 0.01, 1.0]).collect(), smooth: true };
    assert!(points(MAX_ROOF_PROFILE_POINTS).is_valid());
    assert!(!points(MAX_ROOF_PROFILE_POINTS + 1).is_valid());
    let mut m = walls(HOUSE);
    m.push_roof(build_roof(&m, 0, &seed(RoofStyle::Arched, 0.3)).unwrap());
    assert!(!m.validate().iter().any(|w| w.contains("curve") || w.contains("profile")));
    m.roofs[0].planes[0].profile = Some(points(8000));
    assert!(!m.validate().is_empty());
    // It is taken off, and the plane goes on straight.
    assert_eq!(m.roofs[0].planes[0].profile, None);
    assert!(roof_underside_at(&m, 0, Vec2::new(5.0, 1.0)).is_some());
}
