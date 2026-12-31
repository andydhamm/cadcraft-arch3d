//! Dormers in the south slope of a 12 x 8 m house under a 12/12 gable roof, worked out by hand.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch::ceiling::{lowest_underside_over, roof_underside_at};
use cadcraft_arch::dormer::{Built, build, resolve, standing_in};
use cadcraft_doc::arch::{Dormer, DormerKind, RoofEdgeKind, RoofShape, RoofStyle};
use cadcraft_doc::{ArchModel, Level, Roof, RoofDirective, Wall};
use cadcraft_geom::Vec2;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

/// Walls 0.2 m thick and 2.4 m high, gables on the short sides. The roof's underside is `2.5 + y` up to
/// the ridge at y = 4, and its slab is `0.25 * sqrt 2` high.
fn house() -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let c = [v(0.0, 0.0), v(12.0, 0.0), v(12.0, 8.0), v(0.0, 8.0)];
    for i in 0..4 {
        let roof_directive = if i % 2 == 1 { RoofDirective::Gable } else { RoofDirective::Auto };
        m.push_wall(Wall { height: 2.4, exterior: true, roof_directive, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let seed = Roof { pitch_rise: 12.0, overhang: 0.3, thickness: 0.25, ..Roof::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    m.push_roof(roof);
    m
}

const LIFT: f64 = 0.25 * std::f64::consts::SQRT_2;

fn dormer(kind: DormerKind) -> Dormer {
    let base = Dormer { at: v(6.0, 1.0), ..Dormer::of(kind) };
    match kind {
        // 2 m wide, side walls 0.8 high at the front, 6/12.
        DormerKind::Gable | DormerKind::Hip => Dormer { width: 2.0, wall_height: 0.8, pitch: 6.0, window_height: 0.6, ..base },
        DormerKind::Shed => Dormer { width: 2.0, wall_height: 1.0, pitch: 3.0, window_height: 0.7, ..base },
        DormerKind::Arched => Dormer { width: 2.0, wall_height: 0.8, rise: 0.5, window_height: 0.6, ..base },
        _ => base,
    }
}

fn made(kind: DormerKind) -> Built {
    build(&house(), &dormer(kind)).unwrap_or_else(|e| panic!("{kind:?}: {e}"))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn area(ring: &[Vec2]) -> f64 {
    cadcraft_arch::poly::ring_area(ring).abs()
}

#[test]
fn a_gable_dormer_meets_the_roof_in_two_valleys() {
    let b = made(DormerKind::Gable);
    // At the front face the main underside lies at 3.5 and the slab's top at 3.5 + LIFT; the eaves 0.8 up.
    let eave = 3.5 + LIFT + 0.8;
    let lines = b.lines();
    let of = |k| lines.iter().filter(move |e| e.kind == k).collect::<Vec<_>>();
    let ridge = of(RoofEdgeKind::Ridge);
    assert_eq!(ridge.len(), 1);
    // The ridge runs from the front overhang to where the main underside is as high: 2.5 + y = eave + 0.5.
    let back = eave + 0.5 - 2.5;
    assert!(near(ridge[0].za, eave + 0.5) && near(ridge[0].zb, eave + 0.5));
    assert!(near(ridge[0].a.y.min(ridge[0].b.y), 0.8) && near(ridge[0].a.y.max(ridge[0].b.y), back) && near(ridge[0].a.x, 6.0));
    // Each valley runs from there down to the eave, 0.2 out from the wall and 0.1 lower.
    let valleys = of(RoofEdgeKind::Valley);
    assert_eq!(valleys.len(), 2);
    for e in valleys {
        let (top, foot) = if e.a.y > e.b.y { (e.a, e.b) } else { (e.b, e.a) };
        assert!(near(top.x, 6.0) && near(top.y, back), "{e:?}");
        assert!(near((foot.x - 6.0).abs(), 1.2) && near(foot.y, back - 0.6), "{e:?}");
    }
    // The clear opening lies between the walls' inner faces, from the front wall to the join.
    assert!(near(area(&b.inside), 1.7 * (back - 1.15) - 0.85 * 0.85 * 0.5));
}

#[test]
fn hip_shed_and_arched_dormers_join_where_the_heights_agree() {
    let eave = 3.5 + LIFT + 0.8;
    let hip = made(DormerKind::Hip);
    let lines = hip.lines();
    assert_eq!(lines.iter().filter(|e| e.kind == RoofEdgeKind::Hip).count(), 2);
    let ridge = lines.iter().find(|e| e.kind == RoofEdgeKind::Ridge).unwrap();
    // The front slope takes the first metre of the ridge.
    assert!(near(ridge.a.y.min(ridge.b.y), 2.0) && near(ridge.za, eave + 0.5));

    // A shed's roof rises at 1/4 from 1.0 above the slab: 3.5 + LIFT + 1 + v / 4 = 3.5 + v.
    let shed = made(DormerKind::Shed);
    let join = (LIFT + 1.0) / 0.75;
    let valleys: Vec<_> = shed.lines().into_iter().filter(|e| e.kind == RoofEdgeKind::Valley).collect();
    assert!(valleys.len() == 1 && near(valleys[0].a.y, 1.0 + join) && near(valleys[0].b.y, 1.0 + join) && near(valleys[0].a.dist(valleys[0].b), 2.4));

    let arched = made(DormerKind::Arched);
    let crown = arched.lines().iter().filter(|e| e.kind == RoofEdgeKind::Valley).map(|e| e.a.y.max(e.b.y)).fold(0.0, f64::max);
    assert!(near(crown, eave + 0.5 - 2.5));
}

#[test]
fn an_eyebrow_rises_out_of_the_roof() {
    let b = made(DormerKind::Eyebrow);
    // It starts at the main roof's height at its two ends and is 0.9 up in the middle.
    let valleys: Vec<_> = b.lines().into_iter().filter(|e| e.kind == RoofEdgeKind::Valley).collect();
    let top = valleys.iter().map(|e| e.a.y.max(e.b.y)).fold(0.0, f64::max);
    let foot = valleys.iter().map(|e| e.a.y.min(e.b.y)).fold(9.0, f64::min);
    assert!(near(top, 1.9) && near(foot, 1.0), "{foot} {top}");
    assert!(b.cheeks.is_empty() && b.front.is_some());
}

/// Cut straight down anywhere over the dormer, the slabs lie on each other without a gap or an overlap:
/// the main roof's own part, what stays of it under the eaves, and the dormer's roof.
#[test]
fn the_two_roofs_never_overlap_and_leave_no_gap() {
    for kind in DormerKind::ALL {
        let b = made(kind);
        let holds = |r: &[Vec2], p: Vec2| cadcraft_geom::point_in_polygon(r, p);
        for i in 0..70 {
            for j in 0..70 {
                let p = v(4.0317 + 0.0571 * f64::from(i), 0.7123 + 0.0533 * f64::from(j));
                let l = b.frame.local(p);
                let (under, top) = (b.main_at_local(l), b.main_at_local(l) + b.lift_at(l.y));
                let over: Vec<f64> = b.facets.iter().filter(|f| holds(&f.ring, l)).map(|f| f.under.at(l)).collect();
                assert!(over.len() <= 1, "{kind:?}: two facets over {l:?}");
                let rest: Vec<(f64, f64)> = b.rest.iter().filter(|q| holds(&q.ring, l)).map(|q| (q.under.at(l), q.top.at(l))).collect();
                if !holds(&b.hole, p) {
                    assert!(rest.is_empty(), "{kind:?}: a remnant beside the hole at {l:?}");
                    assert!(over.iter().all(|z| *z >= top - 1e-6), "{kind:?}: the dormer's roof cuts the slab at {l:?}");
                } else if kind != DormerKind::Skylight {
                    // Inside the hole there is always the dormer's roof, never above a remnant's top.
                    let z = *over.first().unwrap_or_else(|| panic!("{kind:?}: open to the sky at {l:?}"));
                    assert!(z >= under - 1e-6);
                    assert!(rest.iter().all(|(a, c)| near(*a, under) && near(*c, z) && *c <= top + 1e-6), "{kind:?} {l:?}");
                    // Outside the walls something carries the slab on under the eaves.
                    let walls = kind == DormerKind::Eyebrow && l.y >= 0.0 || kind != DormerKind::Eyebrow && l.x.abs() <= 1.0;
                    assert!(walls || !rest.is_empty(), "{kind:?}: a gap under the eaves at {l:?}");
                }
            }
        }
    }
}

/// A 10 x 8 m house 2.7 high under a roof of `style`, overhang 0.5.
fn styled(style: RoofStyle, rise: f64) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.7, ..Default::default() });
    let c = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 8.0), v(0.0, 8.0)];
    for i in 0..4 {
        m.push_wall(Wall { height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let seed = Roof { pitch_rise: rise, overhang: 0.5, thickness: 0.2, shape: RoofShape { style, ..Default::default() }, ..Roof::default() };
    m.push_roof(cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap());
    m
}

#[test]
fn a_gable_dormer_bends_with_the_roof() {
    // Gambrel: underside 3.867 at y = 0.6, 4.978 at the bend y = 1.267, slope 5/3 then 7/12.
    // The dormer's ridge underside is 5.355, so it meets the upper slope at y = 1.914.
    let m = styled(RoofStyle::Gambrel, 20.0);
    let d =
        Dormer { at: v(5.0, 0.6), width: 2.0, wall_height: 0.6, pitch: 6.0, window_width: 0.9, window_height: 0.48, ..Dormer::of(DormerKind::Gable) };
    let b = build(&m, &d).unwrap();
    assert_eq!(b.main.len(), 2, "one piece per stretch of the profile");
    assert!(near(b.main[0].hi, 1.2666666666666666 - 0.6), "the bend in frame coordinates");
    assert!(near(b.main_at_local(v(0.0, 0.0)), 3.8666666666666667));
    assert_eq!(b.facets.len(), 2, "one facet per slope, cut at the bend: {}", b.facets.len());
    let at_bend: Vec<_> = b.hole.iter().filter(|p| (p.y - 1.2666666666666666).abs() < 1e-6).collect();
    assert!(at_bend.iter().any(|p| p.x < 5.0) && at_bend.iter().any(|p| p.x > 5.0), "a corner pair at the bend: {at_bend:?}");
    let back = b.hole.iter().find(|p| (p.x - 5.0).abs() < 1e-6).unwrap();
    assert!(near(back.y, 1.2666666666666666 + (5.355396792989686 - 4.977777777777778) / (7.0 / 12.0)), "meets at {back:?}");
    let valleys: Vec<_> = b.lines().into_iter().filter(|e| e.kind == RoofEdgeKind::Valley).collect();
    assert!(valleys.len() >= 4, "each valley is bent at the bend: {valleys:?}");
    assert!(valleys.iter().flat_map(|e| [e.a, e.b]).any(|p| p.x < 5.0 && (p.y - 1.2666666666666666).abs() < 1e-6));
    assert!(valleys.iter().flat_map(|e| [e.a, e.b]).any(|p| p.x > 5.0 && (p.y - 1.2666666666666666).abs() < 1e-6));
    // Mansard: underside 3.7 at y = 0.3, 4.8 at the bend y = 0.74, slope 2.5 then 0.25.
    let m = styled(RoofStyle::Mansard, 30.0);
    let d = Dormer { at: v(5.0, 0.3), ..d };
    let b = build(&m, &d).unwrap();
    assert_eq!(b.main.len(), 2);
    assert!(near(b.main_at_local(v(0.0, 0.0)), 3.7));
    assert!(b.hole.iter().any(|p| (p.y - 0.74).abs() < 1e-6 && p.x < 5.0) && b.hole.iter().any(|p| (p.y - 0.74).abs() < 1e-6 && p.x > 5.0));
}

/// One slope of a dormer's roof is one slab on every roof, as high as the others measured upright, and it closes on the main
/// roof: over the whole hole the dormer's top is nowhere lower than the main roof's was.
#[test]
fn every_slope_of_a_dormer_is_one_slab_of_one_height() {
    use cadcraft_doc::arch::DormerKind as K;
    // (style, rise, kind, at, pitch, wall height, facets)
    let cases: &[(RoofStyle, f64, K, Vec2, f64, f64, usize)] = &[
        (RoofStyle::Gable, 6.0, K::Gable, v(5.0, 1.2), 6.0, 0.6, 2),
        (RoofStyle::Gable, 6.0, K::Hip, v(5.0, 1.2), 6.0, 0.6, 3),
        (RoofStyle::Gable, 6.0, K::Shed, v(5.0, 1.2), 2.0, 0.6, 1),
        (RoofStyle::Hip, 6.0, K::Gable, v(5.0, 1.2), 6.0, 0.6, 2),
        (RoofStyle::Hip, 6.0, K::Hip, v(5.0, 1.2), 6.0, 0.6, 3),
        (RoofStyle::Hip, 6.0, K::Shed, v(5.0, 1.2), 2.0, 0.6, 1),
        (RoofStyle::Gambrel, 20.0, K::Gable, v(5.0, 0.6), 6.0, 0.6, 2),
        (RoofStyle::Gambrel, 20.0, K::Shed, v(5.0, 0.6), 6.0, 0.6, 1),
        (RoofStyle::Gambrel, 20.0, K::Hip, v(5.0, 2.0), 1.5, 0.6, 3),
        (RoofStyle::Mansard, 30.0, K::Gable, v(5.0, 0.3), 6.0, 0.6, 2),
        (RoofStyle::Mansard, 30.0, K::Shed, v(5.0, 0.3), 2.0, 0.6, 1),
        (RoofStyle::Mansard, 30.0, K::Hip, v(5.0, 1.5), 0.5, 0.24, 3),
        (RoofStyle::Arched, 6.0, K::Gable, v(5.0, 0.3), 6.0, 0.6, 2),
        (RoofStyle::Arched, 6.0, K::Hip, v(5.0, 0.3), 6.0, 0.6, 3),
        (RoofStyle::Arched, 6.0, K::Shed, v(5.0, 0.3), 3.6, 0.6, 1),
        (RoofStyle::Curved, 6.0, K::Gable, v(5.0, 1.2), 6.0, 0.6, 2),
        (RoofStyle::Curved, 6.0, K::Hip, v(5.0, 1.2), 6.0, 0.6, 3),
        (RoofStyle::Curved, 6.0, K::Shed, v(5.0, 1.2), 1.0, 0.6, 1),
        (RoofStyle::Flat, 6.0, K::Gable, v(5.0, 2.0), 6.0, 1.2, 2),
        (RoofStyle::Flat, 6.0, K::Hip, v(5.0, 2.0), 6.0, 1.2, 3),
        (RoofStyle::Flat, 6.0, K::Shed, v(5.0, 2.0), 2.0, 1.2, 1),
    ];
    for &(style, rise, kind, at, pitch, wall_height, want) in cases {
        let m = styled(style, rise);
        let d = Dormer {
            at,
            width: 1.6,
            pitch,
            wall_height,
            window_width: if kind == K::Hip { 0.0 } else { 0.9 },
            window_height: 0.48,
            rise: 0.5,
            ..Dormer::of(kind)
        };
        let b = build(&m, &d).unwrap_or_else(|e| panic!("{style:?} {kind:?}: {e}"));
        assert_eq!(b.facets.len(), want, "{style:?} {kind:?}: one facet per slope");
        assert!(near(b.lift, b.lift_at(0.0)), "{style:?} {kind:?}: as high as the main roof under its front");
        for f in &b.facets {
            for p in &f.ring {
                assert!(f.under.at(*p) >= b.main_at_local(*p) - 0.002, "{style:?} {kind:?}: its underside is below that of the main roof at {p:?}");
                assert!(f.under.at(*p) + b.lift >= b.main_top_at(*p) - 0.002, "{style:?} {kind:?}: its top is below that of the main roof at {p:?}");
            }
        }
        let straight = !matches!(style, RoofStyle::Gambrel | RoofStyle::Mansard | RoofStyle::Arched | RoofStyle::Curved);
        assert!(b.tips.is_empty() || !straight, "{style:?} {kind:?}: on a straight roof the facets close by themselves");
        let holds = |ring: &[Vec2], p: Vec2| cadcraft_geom::point_in_polygon(ring, p);
        let hole: Vec<Vec2> = b.hole.iter().map(|p| b.frame.local(*p)).collect();
        let mut seen = 0;
        for p in (0..240).flat_map(|i| (0..400).map(move |j| v(-1.2 + 0.0101 * f64::from(i), 0.003 + 0.0097 * f64::from(j)))) {
            if !holds(&hole, p) {
                continue;
            }
            seen += 1;
            let facets = b.facets.iter().filter(|f| holds(&f.ring, p)).map(|f| f.under.at(p) + b.lift);
            let top = facets.chain(b.tips.iter().filter(|t| holds(&t.ring, p)).map(|t| t.top.at(p))).fold(f64::NEG_INFINITY, f64::max);
            // On a border neither side may hold a point.
            let border =
                |ring: &[Vec2]| ring.iter().zip(ring.iter().cycle().skip(1)).any(|(a, c)| cadcraft_arch::poly::point_segment_dist(p, *a, *c) < 1e-6);
            let on_border = b.facets.iter().any(|f| border(&f.ring)) || b.tips.iter().any(|t| border(&t.ring));
            assert!(
                top >= b.main_top_at(p) - 0.002 || on_border,
                "{style:?} {kind:?}: {top} at {p:?}, where the main roof was at {}",
                b.main_top_at(p)
            );
        }
        assert!(seen > 1000, "{style:?} {kind:?}: {seen} points");
    }
}

#[test]
fn a_ceiling_under_the_roof_goes_up_into_the_dormer() {
    let mut m = house();
    assert!(near(roof_underside_at(&m, 0, v(6.0, 2.0)).unwrap(), 4.5));
    m.push_dormer(dormer(DormerKind::Gable));
    let eave = 3.5 + LIFT + 0.8;
    assert!(near(roof_underside_at(&m, 0, v(6.0, 2.0)).unwrap(), eave + 0.5));
    assert!(near(roof_underside_at(&m, 0, v(6.5, 2.0)).unwrap(), eave + 0.25));
    // Beside the walls and past the join the main roof counts as before.
    for (x, y) in [(4.9, 2.0), (6.0, 0.5), (6.0, 3.9), (7.5, 2.0)] {
        assert!(near(roof_underside_at(&m, 0, v(x, y)).unwrap(), 2.5 + y), "{x} {y}");
    }
    let room = [v(5.5, 1.3), v(6.5, 1.3), v(6.5, 1.6), v(5.5, 1.6)];
    let (low, open) = lowest_underside_over(&m, 0, &room);
    assert!(!open && near(low.unwrap().z, eave + 0.25));
}

#[test]
fn a_dormer_that_does_not_fit_says_why_and_stays() {
    let m = house();
    let g = dormer(DormerKind::Gable);
    for (bad, word) in [
        (Dormer { at: v(6.0, 20.0), ..g.clone() }, "no roof plane"),
        (Dormer { at: v(0.3, 1.0), ..g.clone() }, "does not fit"),
        (Dormer { at: v(6.0, 3.0), ..g.clone() }, "does not fit"),
        (Dormer { wall_height: 0.05, window_width: 0.0, ..g.clone() }, "eaves"),
        (Dormer { window_height: 3.0, ..g.clone() }, "window"),
        (Dormer { window_width: 1.95, ..g.clone() }, "window"),
        (Dormer { pitch: 12.0, ..dormer(DormerKind::Shed) }, "flatter"),
        (Dormer { rise: 1.5, ..dormer(DormerKind::Arched) }, "arch"),
        (Dormer { width: 0.31, ..g.clone() }, "narrow"),
        (Dormer { pitch: f64::NAN, ..g.clone() }, "pitch"),
    ] {
        let e = build(&m, &bad).expect_err(word);
        assert!(e.contains(word), "{e} (wanted {word})");
    }
    // A flat roof and a curved one take none.
    let mut flat = m.clone();
    flat.roofs[0].planes[0].slope = 0.01;
    assert!(build(&flat, &g).unwrap_err().contains("flat"));

    // Two in one place: the second waits; moved aside it stands.
    let mut two = m;
    two.push_dormer(g.clone());
    two.push_dormer(Dormer { at: v(7.0, 1.0), ..g });
    let got = resolve(&two);
    assert!(got[0].1.is_ok() && got[1].1.as_ref().is_err_and(|e| e.contains("dm0")));
    two.dormers[1].at.x = 9.0;
    assert_eq!(standing_in(&two).len(), 2);
}

#[test]
fn the_rafters_stop_at_headers_round_a_skylight_and_a_dormer() {
    use cadcraft_arch::boards::Board;
    for kind in [DormerKind::Skylight, DormerKind::Gable, DormerKind::Shed] {
        let mut m = house();
        m.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, whole: true, ..Default::default() });
        let framed = |m: &ArchModel| -> Vec<Board> {
            let frame = cadcraft_arch::frame::HouseFrame::make(m, None);
            frame.roof(m.roofs[0].id).unwrap().iter().map(|x| Board { part: x.key.role.word(), ..x.board.clone() }).collect()
        };
        let whole = framed(&m);
        m.push_dormer(dormer(kind));
        let hole = standing_in(&m)[0].hole.clone();
        let boards = framed(&m);
        let box_of = |ring: &[Vec2]| {
            let far = v(f64::INFINITY, f64::INFINITY);
            ring.iter().fold((far, -far), |(a, b), p| (v(a.x.min(p.x), a.y.min(p.y)), v(b.x.max(p.x), b.y.max(p.y))))
        };
        let (lo, hi) = box_of(&hole);
        let overlap = |b: &Board, lo: Vec2, hi: Vec2| {
            let (a, c) = box_of(&b.ring);
            a.x < hi.x - 1e-6 && c.x > lo.x + 1e-6 && a.y < hi.y - 1e-6 && c.y > lo.y + 1e-6
        };
        assert!(whole.iter().any(|b| overlap(b, lo, hi)));
        // The hole of a gable dormer narrows as it goes up: boards along its edges, and rafters on them, stand in the box
        // round it and not in the hole itself.
        let grid = (0..60).flat_map(|i| (0..60).map(move |k| (f64::from(i) + 0.5, f64::from(k) + 0.5)));
        let points: Vec<Vec2> = grid.map(|(i, k)| v(lo.x + (hi.x - lo.x) * i / 60.0, lo.y + (hi.y - lo.y) * k / 60.0)).collect();
        let holed: Vec<Vec2> = points.into_iter().filter(|p| cadcraft_geom::point_in_polygon(&hole, *p)).collect();
        let into = |b: &Board| holed.iter().any(|p| cadcraft_geom::point_in_polygon(&b.ring, *p));
        let slanted = kind == DormerKind::Gable;
        let through: Vec<&Board> = boards.iter().filter(|b| b.part != "ridge" && if slanted { into(b) } else { overlap(b, lo, hi) }).collect();
        assert!(through.is_empty(), "{kind:?}: {through:?}");
        let count = |part: &str| boards.iter().filter(|b| b.part == part).count();
        assert_eq!((count("header"), count("trimmer")), (4, 4), "{kind:?}: two boards on every side");
        for h in boards.iter().filter(|b| b.part == "header") {
            let (a, b) = box_of(&h.ring);
            let w = b.y - a.y;
            let above = near(a.y, hi.y) || near(a.y, hi.y + w);
            let below = near(b.y, lo.y) || near(b.y, lo.y - w);
            assert!(near(a.x, lo.x) && near(b.x, hi.x) && (above || below), "{kind:?}: {a:?} {b:?}");
        }
        // Below the hole and above it the rafters stand where they stood.
        let feet = |boards: &[Board]| boards.iter().filter(|b| b.part == "rafter" && box_of(&b.ring).0.y < 0.0).count();
        assert!(feet(&whole) - feet(&boards) <= 2, "at most those the trimmers stand in for");
        for (i, a) in boards.iter().enumerate() {
            let (p, q) = box_of(&a.ring);
            let on = |b: &&Board| ["rafter", "header", "trimmer"].contains(&b.part);
            assert!(!boards[i + 1..].iter().filter(on).any(|b| on(&a) && overlap(b, p, q)), "{kind:?}: {a:?} runs into another");
        }
    }
}
