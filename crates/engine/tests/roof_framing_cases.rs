//! Houses whose roofs and ceilings are easy to frame wrong: a wing beside a higher storey, a gable wall in two pieces, an
//! inner corner under low walls, thin and curved roofs, porches on posts and on nothing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cadcraft_arch::frame::{Framed, HouseFrame, Member, MemberRole};
use cadcraft_engine::Session;
use cadcraft_geom::{Vec2, point_in_polygon};
use serde_json::{Value, json};

fn build(steps: &[(&str, Value)]) -> Session {
    let mut s = Session::new();
    s.execute("level.edit", &json!({ "level": 0, "ceilingHeight": 2.4 })).unwrap();
    for (cmd, p) in steps {
        s.execute(cmd, p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    }
    s.execute("framing", &json!({ "enabled": true })).unwrap();
    s
}

fn walls(points: Value, thickness: f64, height: f64) -> (&'static str, Value) {
    ("wall", json!({ "points": points, "closed": true, "thickness": thickness, "exterior": true, "height": height }))
}

fn inside(points: Value, thickness: f64) -> (&'static str, Value) {
    ("wall", json!({ "points": points, "thickness": thickness, "exterior": false, "height": 2.7 }))
}

fn rooms() -> (&'static str, Value) {
    ("roomdetect", json!({}))
}

fn roof(style: &str, pitch: f64) -> (&'static str, Value) {
    ("roofauto", json!({ "style": style, "pitch": pitch, "overhang": 0.4, "thickness": 0.25 }))
}

fn frame(s: &Session) -> HouseFrame {
    HouseFrame::make(&s.doc().unwrap().arch, None)
}

fn notes(h: &HouseFrame) -> Vec<String> {
    h.roof_notes().map(|n| format!("{} {}", n.of.id.0, n.text)).collect()
}

fn of(h: &HouseFrame, framed: Framed, role: MemberRole) -> Vec<Member> {
    h.members().filter(|m| (m.key.host.framed, m.key.role) == (framed, role)).cloned().collect()
}

/// The foot and the top of `m` at `p`.
fn faces(m: &Member, p: Vec2) -> (f64, f64) {
    let at = |[a, b, c]: [f64; 3]| a * p.x + b * p.y + c;
    let u = p.dot(m.board.along.normalized());
    let [foot, top] = m.board.tilt.unwrap_or([[0.0, 0.0, m.board.z.0], [0.0, 0.0, m.board.z.1]]);
    let foot = m.board.seats.iter().filter(|s| u >= s.from && u <= s.to).map(|s| s.z).fold(at(foot), f64::max);
    (foot, m.board.trims.iter().filter(|t| u >= t.from && u <= t.to).map(|t| at(t.plane)).fold(at(top), f64::min))
}

/// The ends of `m`, a hand's width back and a hair past them.
fn ends(m: &Member) -> [(Vec2, Vec2); 2] {
    let d = m.board.along.normalized();
    let mid = m.board.ring.iter().fold(Vec2::ZERO, |a, p| a + *p) / m.board.ring.len() as f64;
    let u: Vec<f64> = m.board.ring.iter().map(|p| (*p - mid).dot(d)).collect();
    let (lo, hi) = (u.iter().copied().fold(0.0, f64::min), u.iter().copied().fold(0.0, f64::max));
    [(mid + d * (lo + 0.05), mid + d * (lo - 6e-3)), (mid + d * (hi - 0.05), mid + d * (hi + 6e-3))]
}

/// The joists over ceilings with an end that neither lies on a board nor ends at one.
fn loose(h: &HouseFrame) -> Vec<String> {
    let all: Vec<Member> = h.members().cloned().collect();
    let held = |m: &Member, (back, past): (Vec2, Vec2)| {
        let (foot, top) = faces(m, back);
        all.iter().filter(|o| o.key != m.key).any(|o| {
            let on = |p: Vec2| point_in_polygon(&o.board.ring, p);
            on(back) && (faces(o, back).1 - foot).abs() < 5e-3 || on(past) && faces(o, past).0 < top - 0.02 && faces(o, past).1 > foot + 0.02
        })
    };
    let joists = of(h, Framed::Ceiling, MemberRole::Joist);
    joists.iter().filter(|m| !ends(m).into_iter().all(|e| held(m, e))).map(|m| m.key.to_string()).collect()
}

fn says(h: &HouseFrame, what: &str) -> bool {
    notes(h).iter().any(|n| n.contains(what))
}

fn wing(between: f64) -> Session {
    build(&[
        walls(json!([[0, 0], [14, 0], [14, 6.5], [8, 6.5], [8, 9], [0, 9]]), 0.2, 2.7),
        inside(json!([[8, 0], [8, 6.5]]), between),
        rooms(),
        ("level", json!({ "above": 0, "name": "Upper" })),
        (
            "wall",
            json!({ "points": [[0, 0], [8, 0], [8, 9], [0, 9]], "closed": true, "thickness": 0.2, "exterior": true, "height": 2.7, "level": 1 }),
        ),
        ("roomdetect", json!({ "level": 1 })),
        ("roofauto", json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25, "level": 1 })),
        ("roofauto", json!({ "style": "gable", "pitch": 6, "overhang": 0.4, "thickness": 0.25, "level": 0 })),
    ])
}

#[test]
fn a_wing_beside_a_higher_storey_has_its_joists_whatever_the_wall_between_is_thick() {
    for between in [0.09, 0.1, 0.12, 0.14, 0.2, 0.25] {
        let h = frame(&wing(between));
        let own = of(&h, Framed::Ceiling, MemberRole::Joist).into_iter().filter(|m| m.board.ring.iter().all(|p| p.x > 7.5)).count();
        assert!(own > 10, "{between}: {own} joists over the wing; {:?}", notes(&h));
        assert!(!says(&h, "left out"), "{between}: {:?}", notes(&h));
        assert!(loose(&h).is_empty(), "{between}: {:?}", loose(&h));
        // The storey's wall goes on up beside the roof of the wing: no tie stands in it.
        let ties = of(&h, Framed::Roof, MemberRole::Tie);
        let wing: Vec<&Member> = ties.iter().filter(|m| m.board.ring.iter().all(|p| p.x > 7.9)).collect();
        assert!(!wing.is_empty() && wing.iter().all(|m| m.board.ring.iter().all(|p| p.x > 8.098)), "{between}");
    }
}

#[test]
fn short_joists_beside_a_hipped_end_stop_at_the_first_long_one() {
    for standard in ["metric", "northAmerican"] {
        for (w, d) in [(11.0, 8.0), (10.0, 7.0), (9.3, 6.4)] {
            let mut s = build(&[walls(json!([[0, 0], [w, 0], [w, d], [0, d]]), 0.2, 2.4), rooms(), roof("hip", 4.0)]);
            s.execute("framing", &json!({ "standard": standard })).unwrap();
            let h = frame(&s);
            assert!(loose(&h).is_empty(), "{standard} {w} x {d}: {:?}", loose(&h));
        }
    }
}

/// Whether the walls are drawn as one or in two pieces, or have an opening, the overhangs over them are framed alike.
#[test]
fn a_gable_wall_in_pieces_has_the_overhang_of_one_in_one_piece() {
    let house = |points: Value, gables: &[&str]| {
        let gables: Vec<Value> = gables.iter().map(|w| json!({ "wall": w, "roof": "gable" })).collect();
        let mut roof = roof("gable", 6.0);
        roof.1["walls"] = json!(gables);
        build(&[walls(points, 0.2, 2.7), rooms(), roof])
    };
    let of_roof = |s: &Session| {
        let h = frame(s);
        let count = |role| of(&h, Framed::Roof, role).len();
        (count(MemberRole::Rafter), count(MemberRole::Lookout), count(MemberRole::FlyRafter))
    };
    let whole = of_roof(&house(json!([[0, 0], [10, 0], [10, 7], [0, 7]]), &["w1", "w3"]));
    assert!(whole.1 > 20 && whole.2 == 4, "{whole:?}");
    for at in [0.6, 2.5, 3.5, 5.0] {
        let parts = of_roof(&house(json!([[0, 0], [10, 0], [10, at], [10, 7], [0, 7]]), &["w1", "w2", "w4"]));
        assert_eq!(parts, whole, "in two at {at}");
    }
    let mut s = house(json!([[0, 0], [10, 0], [10, 7], [0, 7]]), &["w1", "w3"]);
    s.execute("window", &json!({ "wall": "w1", "offset": 2.0, "width": 1.6, "height": 1.2, "sill": 0.9 })).unwrap();
    assert_eq!(of_roof(&s), whole, "with a window");
    s.execute("wall.split", &json!({ "id": "w1", "at": [10, 4.5] })).unwrap();
    assert_eq!(of_roof(&s), whole, "split afterwards");
}

#[test]
fn joists_at_an_inner_corner_under_low_walls_end_at_a_wall_or_a_header() {
    for (style, pitch) in [("hip", 3.0), ("hip", 6.0), ("gable", 4.0), ("gable", 8.0)] {
        for points in [
            json!([[0, 0], [12, 0], [12, 6], [6.5, 6], [6.5, 11], [0, 11]]),
            json!([[0, 0], [12, 0], [12, 6], [9, 6], [9, 10], [3, 10], [3, 6], [0, 6]]),
            json!([[0, 0], [14, 0], [14, 10], [9, 10], [9, 5], [5, 5], [5, 10], [0, 10]]),
        ] {
            let h = frame(&build(&[walls(points.clone(), 0.2, 2.4), rooms(), roof(style, pitch)]));
            assert!(loose(&h).is_empty(), "{style} {pitch} {points}: {:?}", loose(&h));
            assert!(!says(&h, "left out"), "{style} {pitch} {points}: {:?}", notes(&h));
        }
    }
}

#[test]
fn nothing_of_a_ceiling_goes_through_the_studs_of_an_inner_corner() {
    let ell = json!([[0, 0], [12, 0], [12, 6], [6.5, 6], [6.5, 11], [0, 11]]);
    for (thickness, outside, standard) in [(0.1, 0.2, "northAmerican"), (0.12, 0.2, "metric"), (0.2, 0.2, "metric"), (0.1, 0.1651, "metric")] {
        let mut s = build(&[walls(ell.clone(), outside, 2.7), inside(json!([[0, 6], [6.5, 6]]), thickness), rooms(), roof("gable", 6.0)]);
        s.execute("framing", &json!({ "standard": standard })).unwrap();
        let h = frame(&s);
        assert!(loose(&h).is_empty(), "{thickness} {standard}: {:?}", loose(&h));
        let studs: Vec<&Member> = h.members().filter(|m| m.key.host.framed == Framed::Wall && m.board.along == Vec2::ZERO).collect();
        for m in h.members().filter(|m| m.key.host.framed == Framed::Ceiling) {
            for s in &studs {
                let ring = &s.board.ring;
                let mid = ring.iter().fold(Vec2::ZERO, |a, p| a + *p) / ring.len() as f64;
                let inner = ring.iter().map(|p| p.lerp(mid, 0.1)).chain([mid]);
                let (lo, hi) = faces(m, mid);
                let through = s.board.z.0 < hi - 5e-3 && s.board.z.1 > lo + 5e-3 && inner.into_iter().any(|p| point_in_polygon(&m.board.ring, p));
                assert!(!through, "{thickness}: {} goes through {}", m.key, s.key);
            }
        }
    }
}

fn porch(under: bool, thickness: Option<f64>) -> Session {
    let mut plane = json!({ "polygon": [[2, -2.5], [8, -2.5], [8, -0.1], [2, -0.1]], "baseEdge": [2, -2.5, 8, -2.5], "pitch": 2 });
    if let Some(t) = thickness {
        plane["thickness"] = json!(t);
    }
    let mut steps = vec![walls(json!([[0, 0], [10, 0], [10, 7], [0, 7]]), 0.2, 2.7), rooms(), roof("gable", 6.0)];
    if under {
        steps.extend([2.2, 5.0, 7.8].map(|x| ("post", json!({ "at": [x, -2.2], "size": 0.15, "height": 2.2 }))));
        steps.push(("beam", json!({ "from": [2, -2.2], "to": [8, -2.2], "width": 0.12, "depth": 0.24, "bottom": 2.2 })));
    }
    steps.push(("roofplane", plane));
    build(&steps)
}

#[test]
fn a_porch_with_nothing_under_its_rafters_says_so() {
    let h = frame(&porch(false, Some(0.2)));
    assert!(says(&h, "rest on nothing at their lower ends"), "{:?}", notes(&h));
    let h = frame(&porch(true, Some(0.2)));
    assert!(!says(&h, "nothing at their lower"), "{:?}", notes(&h));
}

#[test]
fn a_porch_roof_as_thick_as_one_is_drawn_without_asking_has_rafters_that_fit() {
    let h = frame(&porch(true, None));
    let own: Vec<String> =
        h.roof(cadcraft_doc::arch::ArchId(1)).unwrap().iter().filter(|m| m.key.role == MemberRole::Rafter).map(|m| m.size.to_string()).collect();
    assert!(own.len() > 8 && own.iter().all(|s| s == "2x4"), "{own:?}");
    assert!(says(&h, "2x4"), "{:?}", notes(&h));
}

/// What has no frame keeps its finish, and the ceiling under it its joists.
#[test]
fn a_roof_without_rafters_stays_and_has_joists_under_it() {
    let house = |edit: Value| {
        let mut s = build(&[walls(json!([[0, 0], [10, 0], [10, 7], [0, 7]]), 0.2, 2.7), rooms(), roof("gable", 6.0)]);
        s.execute("roof.edit", &edit).unwrap();
        s.execute("framing", &json!({ "show": "house" })).unwrap();
        s
    };
    let covers = |s: &Session| {
        let scene = cadcraft_arch3d::build(&s.doc().unwrap().arch);
        scene.meshes.iter().filter(|m| m.material.starts_with("roof")).count()
    };
    assert_eq!(covers(&house(json!({ "id": "r0", "pitch": 7 }))), 0, "a framed one shows its rafters alone");
    for (edit, why) in [(json!({ "id": "r0", "style": "arched" }), "curved"), (json!({ "id": "r0", "thickness": 0.07 }), "too thin")] {
        let s = house(edit.clone());
        let h = frame(&s);
        assert!(covers(&s) > 0, "{edit}: the roof is there");
        assert!(says(&h, why), "{edit}: {:?}", notes(&h));
        assert!(of(&h, Framed::Ceiling, MemberRole::Joist).len() > 15, "{edit}: joists do not hang on rafters");
    }
}

/// The hole of a dormer narrows as it goes up: jack rafters stand on boards along its edges there.
#[test]
fn the_roof_beside_a_gable_dormer_is_framed_down_to_the_edges_of_its_hole() {
    let dormer = |x: f64, kind: &str| ("dormer", json!({ "at": [x, 1.0], "kind": kind, "width": 2.0 }));
    let mut steps = vec![walls(json!([[0, 0], [10, 0], [10, 7], [0, 7]]), 0.2, 2.7), rooms(), roof("gable", 12.0)];
    steps.extend([dormer(3.0, "gable"), dormer(7.0, "gable")]);
    let h = frame(&build(&steps));
    let valleys = of(&h, Framed::Roof, MemberRole::Valley);
    assert_eq!(valleys.len(), 4, "two boards at each");
    for v in &valleys {
        let d = v.board.along.normalized();
        let beside = |m: &&Member| ends(m).iter().any(|(_, past)| point_in_polygon(&v.board.ring, *past));
        let own = of(&h, Framed::Roof, MemberRole::Rafter).iter().filter(beside).count();
        assert!((1..=3).contains(&own), "{own} jacks on {}, which runs {d:?}", v.key);
    }
    assert!(!says(&h, "stand further apart") && !says(&h, "left out"), "{:?}", notes(&h));
}

/// Counted by hand: a gable of 10 x 7 at 6 in 12 with an overhang of 0.4.
#[test]
fn both_slopes_of_a_plain_gable_have_the_lookouts_one_counts_by_hand() {
    let h = frame(&build(&[walls(json!([[0, 0], [10, 0], [10, 7], [0, 7]]), 0.2, 2.4), rooms(), roof("gable", 6.0)]));
    let lookouts = of(&h, Framed::Roof, MemberRole::Lookout);
    let at = |low: bool, left: bool| {
        let mid = |m: &&Member| m.board.ring.iter().fold(Vec2::ZERO, |a, p| a + *p) / m.board.ring.len() as f64;
        lookouts.iter().filter(|m| (mid(m).y < 3.5) == low && (mid(m).x < 5.0) == left).count()
    };
    assert_eq!([at(true, true), at(true, false), at(false, true), at(false, false)], [6; 4]);
    // They reach in at least as far as they reach out past the studs.
    for m in &lookouts {
        let x = m.board.ring.iter().map(|p| if p.x < 5.0 { p.x } else { 10.0 - p.x }).fold(f64::MIN, f64::max);
        assert!(x > 0.38, "{} reaches in to {x:.3}", m.key);
    }
}
