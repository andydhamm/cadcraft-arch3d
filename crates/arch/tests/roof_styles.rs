//! The roof styles over a 10 x 8 m house of 0.2 m walls, 2.4 m high, and over an L.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::ceiling::{roof_underside_at, underside_z_of};
use cadcraft_arch::roof::{RoofError, build_roof, build_roof_or_plain, projected_area_sum};
use cadcraft_arch::roof_shape::gable_faces;
use cadcraft_doc::arch::{Parapet, PlanePart, RoofShape, RoofStyle};
use cadcraft_doc::{ArchId, ArchModel, Level, Roof, RoofDirective, RoofEdge, RoofEdgeKind, Wall};
use cadcraft_geom::Vec2;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn walls(ring: &[(f64, f64)]) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(v(a.0, a.1), v(b.0, b.1), 0.2) });
    }
    m
}

/// Wall 0 is the south one, then east, north and west.
fn house() -> ArchModel {
    walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)])
}

fn seed(style: RoofStyle, rise: f64) -> Roof {
    Roof { pitch_rise: rise, overhang: 0.0, thickness: 0.2, shape: RoofShape { style, ..Default::default() }, ..Roof::default() }
}

/// The roof built and put in the model.
fn with(mut m: ArchModel, seed: &Roof) -> ArchModel {
    let roof = build_roof(&m, 0, seed).unwrap_or_else(|e| panic!("{:?}: {e}", seed.shape));
    m.push_roof(roof);
    m
}

fn at(m: &ArchModel, x: f64, y: f64) -> f64 {
    roof_underside_at(m, 0, v(x, y)).unwrap_or_else(|| panic!("no roof over {x}, {y}"))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn of(m: &ArchModel, kind: RoofEdgeKind) -> Vec<RoofEdge> {
    m.roofs[0].edges.iter().filter(|e| e.kind == kind).cloned().collect()
}

/// The planes lie side by side over the whole outline: no gap, no overlap.
fn covers(m: &ArchModel, area: f64) {
    let r = &m.roofs[0];
    let sum: f64 = r.planes.iter().filter(|p| p.is_covering()).map(|p| p.projected_area).sum();
    assert!((sum - area).abs() < 1e-6, "{:?}: {sum} not {area}", r.shape.style);
    for i in 0..60 {
        for j in 0..50 {
            let p = v(-0.0953 + 0.1699 * f64::from(i), -0.0917 + 0.1637 * f64::from(j));
            let over = r.planes.iter().filter(|q| q.is_covering() && cadcraft_geom::point_in_polygon(&q.ring, p)).count();
            assert!(over <= 1, "{:?}: {over} planes over {p:?}", r.shape.style);
        }
    }
}

#[test]
fn gable_style_puts_gables_on_the_short_walls() {
    let m = with(house(), &seed(RoofStyle::Gable, 6.0));
    assert_eq!(m.roofs[0].planes.len(), 2);
    covers(&m, 10.2 * 8.2);
    assert!(near(at(&m, 0.0, 4.0), 2.4 + 0.5 * 4.1));
    let ridge = of(&m, RoofEdgeKind::Ridge);
    assert_eq!(ridge.len(), 1);
    assert!(near(ridge[0].a.dist(ridge[0].b), 10.2) && near(ridge[0].za, 4.45));
}

#[test]
fn a_shed_rises_from_its_low_wall_over_the_whole_house() {
    let m = with(house(), &seed(RoofStyle::Shed, 3.0));
    assert_eq!(m.roofs[0].planes.len(), 1);
    covers(&m, 10.2 * 8.2);
    // The longest wall is the south one: from 2.4 at its face up to 2.4 + 8.2 / 4.
    assert!(near(at(&m, 5.0, -0.1), 2.4) && near(at(&m, 5.0, 8.1), 4.45));
    // A named low wall, and a wall that says so itself.
    let east = Roof { shape: RoofShape { style: RoofStyle::Shed, low_wall: Some(ArchId(1)), ..Default::default() }, ..seed(RoofStyle::Shed, 3.0) };
    let m = with(house(), &east);
    assert!(near(at(&m, 10.1, 4.0), 2.4) && near(at(&m, -0.1, 4.0), 2.4 + 10.2 / 4.0));
    let mut own = house();
    own.walls[2].roof_directive = RoofDirective::Shed;
    let m = with(own, &seed(RoofStyle::Hip, 3.0));
    assert!(near(at(&m, 5.0, 8.1), 2.4) && near(at(&m, 5.0, -0.1), 4.45));
    // An L lies under one slope too.
    let l = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (4.0, 4.0), (4.0, 8.0), (0.0, 8.0)]);
    let m = with(l, &seed(RoofStyle::Shed, 3.0));
    assert_eq!(m.roofs[0].planes.len(), 1);
    assert!(near(projected_area_sum(&m.roofs[0]), 10.2 * 4.2 + 4.2 * 4.0));
}

#[test]
fn a_flat_roof_falls_gently_inside_a_level_parapet() {
    let mut s = seed(RoofStyle::Flat, 6.0);
    s.shape.parapet = Some(Parapet { height: 0.4, cap: 0.05 });
    let m = with(house(), &s);
    let r = &m.roofs[0];
    let count = |part| r.planes.iter().filter(|p| p.part == part).count();
    assert_eq!((count(PlanePart::Deck), count(PlanePart::Parapet), count(PlanePart::Cap)), (1, 4, 4));
    // The deck lies between the walls' inner faces and falls 1 in 50 to the south one.
    let deck = &r.planes[0];
    assert!(near(deck.projected_area, 9.8 * 7.8) && near(deck.slope, 0.02));
    assert!(near(underside_z_of(deck, v(5.0, 0.1)).unwrap(), 2.4) && near(underside_z_of(deck, v(5.0, 7.9)).unwrap(), 2.556));
    // The parapet stands 0.4 above the deck's highest point, all round at one height.
    let top = 2.556 + 0.2 * 1.0004f64.sqrt() + 0.4;
    for p in r.planes.iter().filter(|p| p.part == PlanePart::Parapet) {
        assert!(near(p.eave_z, 2.4) && near(p.eave_z + p.thickness, top), "{p:?}");
    }
    assert!(r.planes.iter().filter(|p| p.part == PlanePart::Cap).all(|p| near(p.eave_z, top)));
    let parapet: f64 = r.planes.iter().filter(|p| p.part == PlanePart::Parapet).map(|p| p.projected_area).sum();
    assert!(near(parapet, 10.2 * 8.2 - 9.8 * 7.8));

    // Without a parapet the deck reaches out over the walls.
    let m = with(house(), &Roof { overhang: 0.5, ..seed(RoofStyle::Flat, 6.0) });
    assert_eq!(m.roofs[0].planes.len(), 1);
    covers(&m, 11.2 * 9.2);
    assert!(near(at(&m, 5.0, -0.1), 2.4));
}

#[test]
fn a_gambrel_breaks_its_slope_on_both_sides() {
    let mut s = seed(RoofStyle::Gambrel, 24.0);
    (s.shape.upper_rise, s.shape.break_height) = (Some(6.0), Some(2.0));
    let m = with(house(), &s);
    assert_eq!(m.roofs[0].planes.len(), 2);
    covers(&m, 10.2 * 8.2);
    // Slope 2 for 1 m, then 0.5 for the other 3.1 m to the ridge.
    assert!(near(at(&m, 5.0, 0.4), 3.4) && near(at(&m, 5.0, 0.9), 4.4) && near(at(&m, 5.0, 4.0), 4.4 + 1.55));
    let knees = of(&m, RoofEdgeKind::Knee);
    assert_eq!(knees.len(), 2);
    assert!(knees.iter().all(|k| near(k.za, 4.4) && near(k.a.dist(k.b), 10.2)));
    assert!(knees.iter().any(|k| near(k.a.y, 0.9)) && knees.iter().any(|k| near(k.a.y, 7.1)));
    assert_eq!(of(&m, RoofEdgeKind::Ridge).len(), 1);
}

#[test]
fn a_mansard_breaks_on_all_four_sides() {
    let mut s = seed(RoofStyle::Mansard, 24.0);
    (s.shape.upper_rise, s.shape.break_height) = (Some(3.0), Some(2.0));
    let m = with(house(), &s);
    assert_eq!(m.roofs[0].planes.len(), 4);
    covers(&m, 10.2 * 8.2);
    for (x, y) in [(5.0, 0.9), (9.1, 4.0), (5.0, 7.1), (0.9, 4.0)] {
        assert!(near(at(&m, x, y), 4.4), "{x} {y}");
    }
    assert!(near(at(&m, 5.0, 4.0), 4.4 + 3.1 / 4.0));
    let knees = of(&m, RoofEdgeKind::Knee);
    assert!(near(knees.iter().map(|k| k.a.dist(k.b)).sum(), 2.0 * (8.2 + 6.2)));
    assert_eq!(of(&m, RoofEdgeKind::Hip).len(), 4);
    // An L breaks all round as well.
    let l = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (4.0, 4.0), (4.0, 8.0), (0.0, 8.0)]);
    let m = with(l, &s);
    assert_eq!(m.roofs[0].planes.len(), 6);
    covers(&m, 10.2 * 4.2 + 4.2 * 4.0);
    assert_eq!(of(&m, RoofEdgeKind::Valley).len(), 1);
}

#[test]
fn a_dutch_gable_stands_on_its_end_slope() {
    let mut s = seed(RoofStyle::DutchGable, 6.0);
    s.shape.break_height = Some(1.0);
    let m = with(house(), &s);
    assert_eq!(m.roofs[0].planes.len(), 4);
    covers(&m, 10.2 * 8.2);
    // The end slope stops 2 m in at 3.4; beyond it the long slopes go on to the ridge.
    assert!(near(at(&m, 8.2, 4.0), 2.4 + 0.5 * 1.9) && near(at(&m, 8.0, 4.0), 4.45));
    let ridge = of(&m, RoofEdgeKind::Ridge);
    assert_eq!(ridge.len(), 1);
    assert!(near(ridge[0].a.dist(ridge[0].b), 10.2 - 4.0) && near(ridge[0].za, 4.45));
    // Each upright gable is 4.2 wide at its foot and 1.05 high.
    let faces = gable_faces(&m.roofs[0].planes);
    assert!(near(faces.iter().map(|f| f.a.dist(f.b)).sum(), 2.0 * 4.2) && faces.iter().all(|f| near(f.z, 3.4)));
    let ends = of(&m, RoofEdgeKind::GableEnd);
    assert_eq!(ends.len(), 2);
    assert!(ends.iter().all(|e| near(e.a.dist(e.b), 4.2) && near(e.za, 3.4) && near(e.a.x, e.b.x)));

    // One wall alone, by its directive.
    let mut own = house();
    own.walls[1].roof_directive = RoofDirective::DutchGable;
    let m = with(own, &seed(RoofStyle::Hip, 6.0));
    assert_eq!(gable_faces(&m.roofs[0].planes).len(), 2);
    assert!(near(at(&m, 10.0, 4.0), 2.45) && near(at(&m, 7.9, 4.0), 4.45), "half of the way up when no height is given");
}

#[test]
fn a_half_hip_cuts_off_the_peak() {
    let mut s = seed(RoofStyle::HalfHip, 6.0);
    s.shape.break_height = Some(1.0);
    let m = with(house(), &s);
    assert_eq!(m.roofs[0].planes.len(), 4);
    covers(&m, 10.2 * 8.2);
    // At the end wall the gable stops at 3.4 and the small hip rises from there.
    assert!(near(at(&m, 10.1, 4.0), 3.4) && near(at(&m, 9.1, 4.0), 3.9) && near(at(&m, 10.1, 1.0), 2.95));
    let ridge = of(&m, RoofEdgeKind::Ridge);
    assert_eq!(ridge.len(), 1);
    assert!(near(ridge[0].a.dist(ridge[0].b), 10.2 - 4.2));
    assert_eq!(of(&m, RoofEdgeKind::Hip).len(), 4);
    let small = m.roofs[0].planes.iter().filter(|p| p.part == PlanePart::Skirt).collect::<Vec<_>>();
    assert!(small.len() == 2 && small.iter().all(|p| near(p.projected_area, 0.5 * 4.2 * 2.1)));
}

#[test]
fn an_arch_is_round_and_level_at_the_crown() {
    let mut s = Roof { overhang: 0.3, ..seed(RoofStyle::Arched, 6.0) };
    s.shape.rise = Some(1.5);
    let m = with(house(), &s);
    assert_eq!(m.roofs[0].planes.len(), 2);
    covers(&m, 10.8 * 8.8);
    assert!(near(at(&m, 5.0, -0.1), 2.4) && near(at(&m, 5.0, 4.0), 3.9));
    // Every point of the profile lies on the circle through the eaves and the crown.
    let radius = (4.1f64 * 4.1 + 1.5 * 1.5) / 3.0;
    let profile = m.roofs[0].planes[0].profile.clone().unwrap();
    assert!(profile.smooth && profile.points.len() > 8);
    for [d, z] in profile.points {
        assert!((((4.1 - d).powi(2) + (z + radius - 1.5).powi(2)).sqrt() - radius).abs() < 1e-9, "{d} {z}");
    }
    // Between two points it is no more than a few millimetres off.
    let y = 1.234;
    let round = 2.4 + (radius * radius - (4.0f64 - y).powi(2)).sqrt() - (radius - 1.5);
    assert!((at(&m, 5.0, y) - round).abs() < 0.005);
}

#[test]
fn a_curved_roof_goes_through_its_points() {
    let m = with(house(), &seed(RoofStyle::Curved, 6.0));
    assert!(near(at(&m, 5.0, 4.0), 2.4 + 2.05) && near(at(&m, 5.0, 1.95), 2.4 + 1.025), "an S by default");
    let mut s = seed(RoofStyle::Curved, 6.0);
    s.shape.through = vec![[1.0, 1.5], [2.0, 1.8]];
    let m = with(house(), &s);
    assert!(near(at(&m, 5.0, -0.1), 2.4) && near(at(&m, 5.0, 1.95), 3.9) && near(at(&m, 5.0, 4.0), 4.2), "stretched to the ridge");
    covers(&m, 10.2 * 8.2);
}

#[test]
fn a_style_that_does_not_fit_is_refused_with_a_reason() {
    let shape = |style, f: &dyn Fn(&mut RoofShape)| {
        let mut s = seed(style, 6.0);
        f(&mut s.shape);
        build_roof(&house(), 0, &s).map(|r| r.planes.len())
    };
    for bad in [
        shape(RoofStyle::Gambrel, &|s| s.upper_rise = Some(9.0)),
        shape(RoofStyle::Gambrel, &|s| s.break_height = Some(3.0)),
        shape(RoofStyle::DutchGable, &|s| s.break_height = Some(5.0)),
        shape(RoofStyle::HalfHip, &|s| s.break_height = Some(5.0)),
        shape(RoofStyle::Arched, &|s| s.rise = Some(5.0)),
    ] {
        assert!(matches!(bad, Err(RoofError::Shape(_))), "{bad:?}");
    }
    // A half round arch has no room for an overhang.
    let mut round = seed(RoofStyle::Arched, 6.0);
    round.shape.rise = Some(4.1);
    assert!(build_roof(&house(), 0, &round).is_ok());
    assert!(matches!(build_roof(&house(), 0, &Roof { overhang: 0.4, ..round.clone() }), Err(RoofError::Shape(_))));
    // One arch does not span an L; the plain roof stands in and the style stays.
    let l = walls(&[(0.0, 0.0), (10.0, 0.0), (10.0, 3.0), (4.0, 3.0), (4.0, 8.0), (0.0, 8.0)]);
    let arch = seed(RoofStyle::Arched, 6.0);
    assert!(matches!(build_roof(&l, 0, &arch), Err(RoofError::Shape(_))));
    let plain = build_roof_or_plain(&l, 0, &arch).unwrap();
    assert!(plain.shape == arch.shape && plain.planes.iter().all(|p| p.profile.is_none()));
    // Numbers out of reach never build.
    assert!(shape(RoofStyle::Flat, &|s| s.fall = Some(f64::NAN)).is_err());
    assert!(shape(RoofStyle::Flat, &|s| s.parapet = Some(Parapet { height: -1.0, cap: 0.0 })).is_err());
}

#[test]
fn a_plain_roof_stores_nothing_new() {
    let mut m = house();
    m.walls[1].roof_directive = RoofDirective::Gable;
    let plain = Roof { shape: RoofShape::default(), ..seed(RoofStyle::Hip, 6.0) };
    let m = with(m, &plain);
    let text = format!("{:?}", m.roofs[0].planes);
    assert!(text.contains("profile: None"));
    let json = serde_json::to_string(&m.roofs[0]).unwrap();
    for key in ["shape", "profile", "part"] {
        assert!(!json.contains(&format!("\"{key}\"")), "{json}");
    }
}
