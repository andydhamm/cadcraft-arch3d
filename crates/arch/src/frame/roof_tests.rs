//! What must hold for the frame of a roof and of the ceilings under it: rafters that lie on the plates and end at a board,
//! joists on the plates, on ledgers or beside the rafters, and no piece in another one.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{ArchId, Dormer, DormerKind, FrameSettings, LumberStandard, Roof, RoofFraming, RoofShape, RoofStyle, Room, Wall};
use cadcraft_geom::Vec2;

use super::wall_tests::{inside, round};
use super::{Framed, HouseFrame, Member, MemberRole};
use crate::boards::Board;
use crate::drawn::every_way;
use MemberRole::{Blocking, Hip, Joist, Ledger, Lookout, Plate, Rafter, Ridge, Tie, Valley};

/// How a test house is made.
#[derive(Clone, Copy)]
struct House {
    wall: f64,
    ceiling: f64,
    pitch: f64,
    style: RoofStyle,
    /// Turned by so many degrees about the drawing's zero.
    turn: f64,
}

const PLAIN: House = House { wall: 2.7, ceiling: 2.4, pitch: 6.0, style: RoofStyle::Gable, turn: 0.0 };

fn turn(corners: &[(f64, f64)], by: f64) -> Vec<(f64, f64)> {
    let (s, c) = by.to_radians().sin_cos();
    // To the millimetre, as a drawing that was read in has them.
    let mm = |v: f64| if by == 0.0 { v } else { (v * 1e3).round() / 1e3 };
    corners.iter().map(|(x, y)| (mm(x * c - y * s), mm(x * s + y * c))).collect()
}

/// A house round `corners` with an inside wall across it, a flat ceiling and a roof.
fn over(corners: &[(f64, f64)], h: House) -> ArchModel {
    let mut m = round(&turn(corners, h.turn));
    m.walls.iter_mut().for_each(|w| w.height = h.wall);
    let middle = turn(&[(0.0, 3.2), (8.0, 3.2)], h.turn);
    inside(&mut m, middle[0], middle[1]);
    m.walls.iter_mut().for_each(|w| w.height = h.wall);
    find_rooms(&mut m, h.ceiling);
    let broken = matches!(h.style, RoofStyle::Gambrel | RoofStyle::Mansard);
    let shape = RoofShape { style: h.style, upper_rise: broken.then_some(4.0), break_height: broken.then_some(1.8), ..Default::default() };
    let pitch_rise = if broken { 18.0 } else { h.pitch };
    let wish = Roof { shape, pitch_rise, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
    let roof = crate::roof::build_roof(&m, 0, &wish).expect("a roof");
    m.push_roof(roof);
    m
}

/// Gives `m` the rooms between its walls, their flat ceilings at `ceiling`.
fn find_rooms(m: &mut ArchModel, ceiling: f64) {
    let found = crate::room::detect_rooms_at_level(m, 0);
    m.rooms = found.into_iter().enumerate().map(|(k, r)| Room { ceiling_height: Some(ceiling), id: ArchId(k as u32), ..r }).collect();
}

const SQUARE: [(f64, f64); 4] = [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)];
const ELL: [(f64, f64); 6] = [(0.0, 0.0), (11.0, 0.0), (11.0, 5.0), (8.0, 5.0), (8.0, 9.0), (0.0, 9.0)];

fn frame(m: &ArchModel) -> HouseFrame {
    HouseFrame::make(m, None)
}

fn of(h: &HouseFrame, framed: Framed, role: MemberRole) -> Vec<Member> {
    h.members().filter(|m| (m.key.host.framed, m.key.role) == (framed, role)).cloned().collect()
}

fn plane([a, b, c]: [f64; 3], p: Vec2) -> f64 {
    a * p.x + b * p.y + c
}

/// The foot and the top of `b` at `p`, with its notches and its cuts.
fn faces(b: &Board, p: Vec2) -> (f64, f64) {
    let [foot, top] = b.tilt.unwrap_or([[0.0, 0.0, b.z.0], [0.0, 0.0, b.z.1]]);
    let u = p.dot(b.along.normalized());
    let lo = b.seats.iter().filter(|s| u > s.from - 1e-9 && u < s.to + 1e-9).map(|s| s.z).fold(plane(foot, p), f64::max);
    let hi = b.trims.iter().filter(|t| u > t.from - 1e-9 && u < t.to + 1e-9).map(|t| plane(t.plane, p)).fold(plane(top, p), f64::min);
    (lo, hi)
}

fn extent(b: &Board, d: Vec2) -> (f64, f64) {
    b.ring.iter().map(|p| p.dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, z), v| (a.min(v), z.max(v)))
}

/// The common part of two boards seen from above, drawn in a little, and how deep one stands in the other there.
fn clash(a: &Board, b: &Board) -> f64 {
    let mut ring = a.ring.clone();
    for (p, q) in b.ring.iter().zip(b.ring.iter().cycle().skip(1)) {
        ring = super::roof::cut::left_of(&ring, *p + (*q - *p).normalized().perp() * 2e-3, *q - *p);
    }
    if ring.len() < 3 || crate::poly::ring_area(&ring) < 1e-5 {
        return 0.0;
    }
    let mid = crate::poly::centre(&ring);
    let deep = |p: Vec2| {
        let ((f, t), (g, u)) = (faces(a, p), faces(b, p));
        t.min(u) - f.max(g)
    };
    ring.iter().map(|p| deep(p.lerp(mid, 0.02))).chain([deep(mid)]).fold(0.0, f64::max)
}

fn styles() -> Vec<(&'static str, ArchModel)> {
    let mut out = Vec::new();
    for turn in [0.0, 30.0, 47.3] {
        for style in [RoofStyle::Hip, RoofStyle::Gable, RoofStyle::Shed, RoofStyle::Gambrel, RoofStyle::Mansard, RoofStyle::DutchGable] {
            out.push((style.key(), over(&SQUARE, House { style, turn, ..PLAIN })));
        }
        for (wall, pitch) in [(2.4, 6.0), (2.4, 3.0), (2.7, 9.0)] {
            out.push(("ell, hip", over(&ELL, House { style: RoofStyle::Hip, wall, pitch, turn, ..PLAIN })));
            out.push(("ell, gable", over(&ELL, House { wall, pitch, turn, ..PLAIN })));
        }
    }
    out
}

/// The heights of the plates and of the ceiling joists, for the walls and the pitches one builds.
#[test]
fn plates_and_joists_lie_where_the_rules_put_them() {
    for (wall, pitch, plate, joist, ties) in
        [(2.7, 6.0, 2.768, 2.4, true), (2.7, 8.0, 2.787, 2.4, true), (2.4, 6.0, 2.468, 2.468, false), (2.4, 3.0, 2.434, 2.434, false)]
    {
        let h = frame(&over(&SQUARE, House { wall, pitch, ..PLAIN }));
        let tops: Vec<f64> = h.wall(ArchId(0)).unwrap().iter().filter(|m| m.key.role == Plate).map(|m| m.board.z.1).collect();
        let top = tops.into_iter().fold(0.0, f64::max);
        assert!((top - plate).abs() < 1e-3, "{wall} {pitch}: the plates end at {top}");
        let joists = of(&h, Framed::Ceiling, Joist);
        assert!(
            joists.len() > 20 && joists.iter().all(|j| (j.board.z.0 - joist).abs() < 1e-3),
            "{wall} {pitch}: {:?}",
            joists.first().map(|j| j.board.z)
        );
        // Joists on ledgers do not hold the rafters: ties on the plates do.
        let across = |l: &Member| l.board.along.normalized().x.abs() > 0.9;
        assert_eq!(of(&h, Framed::Ceiling, Ledger).iter().any(across), ties, "{wall} {pitch}");
        let found = of(&h, Framed::Roof, Tie);
        assert_eq!(!found.is_empty(), ties, "{wall} {pitch}");
        assert!(found.iter().all(|t| (t.board.z.0 - plate).abs() < 1e-3));
        // The inside wall ends under the joists.
        let inner = h.wall(ArchId(4)).unwrap().iter().map(|m| m.board.z.1).fold(0.0, f64::max);
        assert!((inner - joist).abs() < 1e-3, "{wall} {pitch}: the inside wall ends at {inner}");
    }
}

#[test]
fn no_piece_of_a_roof_or_a_ceiling_stands_in_another_one() {
    for (name, m) in styles() {
        let h = frame(&m);
        let all: Vec<&Member> = h.members().collect();
        let boxes: Vec<_> = all.iter().map(|m| (extent(&m.board, Vec2::X), extent(&m.board, Vec2::Y))).collect();
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate().skip(i + 1) {
                let new = |m: &Member| matches!(m.key.host.framed, Framed::Roof | Framed::Ceiling);
                let apart = |p: (f64, f64), q: (f64, f64)| p.0 > q.1 || q.0 > p.1;
                if !(new(a) || new(b)) || apart(boxes[i].0, boxes[j].0) || apart(boxes[i].1, boxes[j].1) {
                    continue;
                }
                let deep = clash(&a.board, &b.board);
                assert!(deep < 4e-3, "{name}: {} is {deep:.4} in {}", a.key, b.key);
            }
        }
    }
}

/// A rafter lies on a plate with a notch, or on nothing between two boards; its foot is the underside of the roof.
#[test]
fn every_rafter_ends_at_something_and_none_is_left_out() {
    for (name, m) in styles() {
        let h = frame(&m);
        let notes: Vec<_> = h.roof_notes().map(|n| n.text.clone()).collect();
        // At the corner of an ell one joist can end at nothing.
        assert!(notes.iter().filter(|n| n.contains("left out")).all(|n| n.starts_with("1 joist ")), "{name}: {notes:?}");
        let roof: Vec<&Member> = h.roof(m.roofs[0].id).unwrap().iter().collect();
        for r in roof.iter().filter(|r| r.key.role == Rafter) {
            let d = r.board.along.normalized();
            let up = r.board.tilt.map_or(0.0, |[f, _]| Vec2::new(f[0], f[1]).dot(d));
            let (lo, hi) = extent(&r.board, d);
            let v = r.board.ring.iter().map(|p| p.dot(d.perp())).sum::<f64>() / r.board.ring.len() as f64;
            let past = d * if up > 0.0 { hi + 6e-3 } else { lo - 6e-3 } + d.perp() * v;
            let (f, t) = faces(&r.board, past);
            let meets = |o: &&&Member| {
                let (g, u) = faces(&o.board, past);
                !std::ptr::eq(**o, *r) && cadcraft_geom::point_in_polygon(&o.board.ring, past) && t.min(u) - f.max(g) > 0.03
            };
            let top = m.roofs[0].planes.iter().any(|p| cadcraft_geom::point_in_polygon(&p.ring, past));
            assert!(roof.iter().any(|o| meets(&o)) || !top, "{name}: nothing is at the upper end of {}", r.key);
            let mid = crate::poly::centre(&r.board.ring);
            let under = m.roofs[0].planes.iter().filter(|p| cadcraft_geom::point_in_polygon(&p.ring, mid));
            let under: Vec<f64> = under.filter_map(|p| crate::ceiling::underside_z_of(p, mid)).collect();
            let foot = r.board.tilt.map_or(r.board.z.0, |[f, _]| plane(f, mid));
            assert!(under.iter().any(|z| (z - foot).abs() < 2e-3), "{name}: the foot of {} lies at {foot}, the roof at {under:?}", r.key);
        }
    }
}

/// Between two rafters, and between two joists, is never more than the distance asked for.
#[test]
fn rafters_and_ceiling_joists_stand_no_further_apart_than_asked_for() {
    for (standard, rafter, joist) in [(LumberStandard::NorthAmerican, 0.6096, 0.4064), (LumberStandard::Metric, 0.6, 0.4)] {
        for style in [RoofStyle::Gable, RoofStyle::Hip] {
            let mut m = over(&SQUARE, House { style, pitch: 12.0, ..PLAIN });
            m.frame = Some(FrameSettings { enabled: true, standard, ..Default::default() });
            let h = frame(&m);
            for (list, way, most) in [(of(&h, Framed::Roof, Rafter), Vec2::Y, rafter), (of(&h, Framed::Ceiling, Joist), Vec2::Y, joist)] {
                // Those over the middle of the house, by their place along it.
                let along = |m: &&Member| {
                    m.board.along.normalized().cross(way).abs() < 1e-6 && extent(&m.board, way).0 < 2.0 && extent(&m.board, way).1 > 2.2
                };
                let mut x: Vec<f64> = list.iter().filter(along).map(|m| crate::poly::centre(&m.board.ring).x).collect();
                x.sort_by(f64::total_cmp);
                assert!(x.len() > 5, "{style:?}: {x:?}");
                assert!(x.windows(2).all(|w| w[1] - w[0] < most + 1e-3), "{style:?}: {x:?}");
            }
        }
    }
}

#[test]
fn a_hip_roof_has_four_hips_and_an_ell_a_valley() {
    let h = frame(&over(&SQUARE, House { style: RoofStyle::Hip, ..PLAIN }));
    let count = |h: &HouseFrame, role| of(h, Framed::Roof, role).len();
    assert_eq!((count(&h, Hip), count(&h, Ridge), count(&h, Valley), count(&h, Lookout)), (4, 1, 0, 0));
    let h = frame(&over(&ELL, House { style: RoofStyle::Hip, ..PLAIN }));
    assert_eq!((count(&h, Hip), count(&h, Valley)), (6, 1), "one of them joins the two ridges");
    let h = frame(&over(&SQUARE, PLAIN));
    assert_eq!((count(&h, Hip), count(&h, Ridge)), (0, 1));
    assert!(count(&h, Lookout) >= 8 && count(&h, MemberRole::FlyRafter) == 4);
}

/// The ridge is one size deeper than the rafters, or the one asked for.
#[test]
fn what_a_roof_is_given_counts_for_it_alone() {
    let mut m = over(&SQUARE, PLAIN);
    let sizes = |m: &ArchModel, role| {
        let mut all: Vec<String> = of(&frame(m), Framed::Roof, role).iter().map(|m| m.size.to_string()).collect();
        all.sort();
        all.dedup();
        all
    };
    assert_eq!((sizes(&m, Rafter), sizes(&m, Ridge)), (vec!["2x8".to_string()], vec!["2x10".to_string()]));
    let named = cadcraft_doc::arch::LumberSize::named;
    m.roofs[0].framing =
        Some(Box::new(RoofFraming { rafter: named("2x6"), ridge: named("2x12"), lookouts: Some(false), ties: Some(false), ..Default::default() }));
    assert_eq!((sizes(&m, Rafter), sizes(&m, Ridge)), (vec!["2x6".to_string()], vec!["2x12".to_string()]));
    assert!(sizes(&m, Lookout).is_empty() && sizes(&m, Tie).is_empty());
}

#[test]
fn a_vaulted_room_has_no_joists_and_no_ties_over_it() {
    let mut m = over(&SQUARE, PLAIN);
    m.rooms.iter_mut().for_each(|r| r.flat_ceiling = false);
    let h = frame(&m);
    assert!(of(&h, Framed::Ceiling, Joist).is_empty() && of(&h, Framed::Roof, Tie).is_empty());
    assert!(!of(&h, Framed::Roof, Rafter).is_empty());
}

#[test]
fn a_curved_roof_is_not_framed_and_says_so() {
    let m = over(&SQUARE, House { style: RoofStyle::Arched, ..PLAIN });
    let h = frame(&m);
    assert!(h.roof(m.roofs[0].id).is_none_or(|r| r.is_empty()));
    assert!(h.roof_notes().any(|n| n.text.contains("curved")));
}

/// Many roofs in one place would each be laid out with all the others.
#[test]
fn a_heap_of_roofs_is_not_framed_and_a_row_of_them_is() {
    let one = over(&SQUARE, PLAIN).roofs[0].clone();
    let many = |by: f64| {
        let mut m = over(&SQUARE, PLAIN);
        m.roofs.clear();
        for k in 0..64 {
            let mut r = one.clone();
            r.manual = true;
            let planes = r.planes.clone();
            r.planes = planes.iter().cycle().take(32).cloned().collect();
            for p in &mut r.planes {
                p.ring.iter_mut().for_each(|q| q.x += by * f64::from(k));
                p.base_edge[0] += by * f64::from(k);
                p.base_edge[2] += by * f64::from(k);
            }
            if by > 0.0 {
                r.planes.truncate(2);
            }
            m.push_roof(r);
        }
        m
    };
    let framed = |m: &ArchModel| {
        let h = frame(m);
        let notes = h.roof_notes().filter(|n| n.text.contains("too many slopes")).count();
        (m.roofs.iter().filter(|r| h.roof(r.id).is_some_and(|b| b.len() > 10)).count(), notes)
    };
    let heap = many(0.0);
    let start = std::time::Instant::now();
    assert_eq!(framed(&heap), (0, 64));
    assert!(start.elapsed().as_secs_f64() < 20.0, "{:?}", start.elapsed());
    assert!(frame(&heap).planes_shown(&heap, &heap.roofs[0]).is_empty(), "the finished roofs stay");
    assert_eq!(framed(&many(12.0)), (64, 0));
}

#[test]
fn a_dormer_leaves_its_hole_free_and_says_that_its_walls_have_no_frame() {
    let mut m = over(&SQUARE, House { pitch: 12.0, ..PLAIN });
    let whole = of(&frame(&m), Framed::Roof, Rafter).len();
    let at = Vec2::new(4.0, 1.0);
    m.push_dormer(Dormer { at, width: 1.6, wall_height: 0.7, pitch: 6.0, window_height: 0.5, ..Dormer::of(DormerKind::Gable) });
    let built = crate::dormer::standing_in(&m);
    let Some(hole) = built.first().map(|b| b.hole.clone()) else { panic!("the dormer stands") };
    let h = frame(&m);
    for r in h.roof(m.roofs[0].id).unwrap().iter().filter(|r| r.key.role != Ridge) {
        let on = super::roof::cut::common(&r.board.ring, &crate::poly::ensure_ccw(&hole));
        assert!(crate::poly::ring_area(&on) < 1e-4, "{} runs through the dormer", r.key);
    }
    assert!(of(&h, Framed::Roof, Rafter).len() >= whole - 3);
    assert!(h.roof_notes().any(|n| n.text.contains("dormers")));
}

/// On a bent roof the rafters still stop at a dormer's hole and end at headers,
/// stretch by stretch of the profile.
#[test]
fn a_dormer_on_a_bent_roof_ends_its_rafters_at_headers() {
    // Box B as drawn by hand: walls 10 by 8, a room, a roofauto-shaped roof.
    for (style, pitch, at) in [(RoofStyle::Gambrel, 20.0, Vec2::new(5.0, 0.6)), (RoofStyle::Mansard, 30.0, Vec2::new(5.0, 0.3))] {
        let mut m = ArchModel { frame: Some(FrameSettings { enabled: true, whole: true, ..Default::default() }), ..Default::default() };
        let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
        for i in 0..4 {
            m.push_wall(Wall { height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        find_rooms(&mut m, 2.4);
        let wish = Roof {
            shape: RoofShape { style, ..Default::default() },
            pitch_rise: pitch,
            pitch_run: 12.0,
            overhang: 0.5,
            thickness: 0.2,
            ..Default::default()
        };
        m.push_roof(crate::roof::build_roof(&m, 0, &wish).expect("a roof"));
        m.push_dormer(Dormer { at, width: 2.0, wall_height: 0.6, pitch: 6.0, window_height: 0.48, ..Dormer::of(DormerKind::Gable) });
        let Some(hole) = crate::dormer::standing_in(&m).first().map(|b| b.hole.clone()) else {
            panic!("the dormer stands on {style:?}: {:?}", crate::dormer::resolve(&m));
        };
        let h = frame(&m);
        for r in h.roof(m.roofs[0].id).unwrap().iter().filter(|r| r.key.role != Ridge) {
            let on = super::roof::cut::common(&r.board.ring, &crate::poly::ensure_ccw(&hole));
            assert!(crate::poly::ring_area(&on) < 1e-4, "{style:?}: {} runs through the dormer", r.key);
        }
        assert!(of(&h, Framed::Roof, MemberRole::Header).len() >= 1, "{style:?}: a header carries the cut rafters");
        assert!(of(&h, Framed::Roof, MemberRole::Trimmer).len() >= 1, "{style:?}: trimmers stand beside the hole");
    }
}

/// The way walls are drawn, and what was framed before, say nothing about the result.
#[test]
fn the_frame_is_the_same_however_the_walls_are_drawn_and_whatever_was_there_before() {
    let boards = |h: &HouseFrame| {
        let mut all: Vec<String> =
            h.members().filter(|m| m.key.host.framed != Framed::Wall).map(|m| format!("{} {:.4?}", m.key, m.board.z)).collect();
        all.sort();
        all
    };
    let m = over(&ELL, House { wall: 2.4, style: RoofStyle::Hip, ..PLAIN });
    let whole = frame(&m);
    for w in every_way(&m) {
        let again = frame(&w);
        assert_eq!(boards(&again).len(), boards(&whole).len());
    }
    let mut higher = m.clone();
    higher.roofs[0].framing = Some(Box::new(RoofFraming { ties: Some(false), rafter_spacing: Some(0.4), ..Default::default() }));
    let moved = HouseFrame::make(&higher, Some(frame(&m)));
    assert_eq!(boards(&moved), boards(&frame(&higher)));
    assert_eq!(boards(&HouseFrame::make(&m, Some(moved))), boards(&whole));
}

/// A wall that ends under the ceiling joists says nothing about the roof over them.
#[test]
fn an_inside_wall_that_moves_leaves_the_roof_alone() {
    for wall in [2.4, 2.7] {
        let mut m = over(&SQUARE, House { wall, ..PLAIN });
        let before = frame(&m);
        for d in [0.0, 0.1] {
            m.walls[4].start.y += d;
            m.walls[4].end.y += d;
            find_rooms(&mut m, PLAIN.ceiling);
            let after = HouseFrame::make(&m, Some(before.clone()));
            let (a, b) = (before.roof(m.roofs[0].id).unwrap(), after.roof(m.roofs[0].id).unwrap());
            assert!(std::ptr::eq(a.as_ptr(), b.as_ptr()), "{wall} {d}: the roof is framed again");
        }
    }
}

/// Walls between the rooms that end at an outside wall leave its ledger whole: every room has its joists.
#[test]
fn rooms_side_by_side_have_joists_from_end_to_end() {
    for (wall, by) in [(2.4, 0.0), (2.7, 0.0), (2.7, 30.0)] {
        let mut m = over(&SQUARE, House { wall, turn: by, ..PLAIN });
        let ends = turn(&[(2.7, 0.0), (2.7, 3.2), (5.4, 0.0), (5.4, 3.2), (4.0, 3.2), (4.0, 6.0)], by);
        for p in ends.chunks(2) {
            inside(&mut m, p[0], p[1]);
        }
        m.walls.iter_mut().for_each(|w| w.height = wall);
        find_rooms(&mut m, PLAIN.ceiling);
        assert_eq!(m.rooms.len(), 5);
        let h = frame(&m);
        for r in &m.rooms {
            let joists = h.ceiling(r.id).map_or(0, |c| c.iter().filter(|m| m.key.role == Joist).count());
            assert!(joists >= 5, "{wall} {by}: {joists} joists over {:?}", r.id);
        }
        assert!(!h.roof_notes().any(|n| n.text.contains("left out")), "{wall} {by}");
    }
}

/// Joists on the plates have their ends cut along the rafters, and a piece between them stands over the inside wall.
#[test]
fn joists_on_low_plates_are_cut_along_the_rafters() {
    let mut m = over(&SQUARE, House { wall: 2.4, pitch: 3.0, ..PLAIN });
    let rafter = cadcraft_doc::arch::LumberSize::named("2x4");
    m.roofs[0].framing = Some(Box::new(RoofFraming { rafter, ..Default::default() }));
    let h = frame(&m);
    let joists = of(&h, Framed::Ceiling, Joist);
    assert!(joists.iter().any(|j| !j.board.trims.is_empty()));
    for j in &joists {
        for t in &j.board.trims {
            let mid = crate::poly::centre(&j.board.ring);
            let d = j.board.along.normalized();
            let p = mid + d * ((t.from + t.to) / 2.0 - mid.dot(d));
            let (lo, hi) = faces(&j.board, p);
            assert!(hi - lo > 0.04, "{}: {lo} {hi}", j.key);
        }
    }
    assert!(!of(&h, Framed::Ceiling, Blocking).is_empty());
}

/// The dormers of a house with `m`'s roof, one of each kind asked for.
fn with_dormer(mut m: ArchModel, kind: DormerKind, ats: &[Vec2]) -> ArchModel {
    for &at in ats {
        for (pitch, wall_height) in [(6.0, 0.6), (3.0, 0.6), (6.0, 1.2), (3.0, 1.2), (3.0, 1.1), (4.0, 1.1)] {
            let mut trial = m.clone();
            trial.push_dormer(Dormer { at, width: 1.6, wall_height, pitch, window_width: 0.9, window_height: 0.48, ..Dormer::of(kind) });
            if crate::dormer::standing_in(&trial).iter().any(|b| b.kind == kind) {
                return trial;
            }
        }
    }
    panic!("no place for a {kind:?} dormer: {:?}", crate::dormer::resolve(&m));
}

fn dormer_members(h: &HouseFrame, role: MemberRole) -> Vec<Member> {
    h.members().filter(|m| m.key.host.framed == Framed::Dormer && m.key.role == role).cloned().collect()
}

#[test]
fn a_gable_dormer_has_three_rafters_a_side_and_a_ridge() {
    // 2 m wide at 0.6096 spacing from the front corner: the fixed rafter at
    // the front, and layout rafters at the second and third places on the
    // layout that stand clear of the fixed one.
    let mut m = over(&SQUARE, House { pitch: 12.0, ..PLAIN });
    m.push_dormer(Dormer { at: Vec2::new(4.0, 1.0), width: 2.0, wall_height: 0.6, pitch: 6.0, window_height: 0.48, ..Dormer::of(DormerKind::Gable) });
    let built = crate::dormer::standing_in(&m);
    assert_eq!(built.len(), 1, "the dormer stands");
    let h = frame(&m);
    let rafters = dormer_members(&h, Rafter);
    assert_eq!(rafters.len(), 6, "three a side: {rafters:?}");
    assert_eq!(dormer_members(&h, Ridge).len(), 1, "one ridge");
    assert!(dormer_members(&h, Hip).is_empty() && dormer_members(&h, Valley).is_empty());
    // Every rafter lies over its facet, foot on the dormer's underside and
    // top inside the dormer's roof.
    for r in &rafters {
        let mid = crate::poly::centre(&r.board.ring);
        let facet = built[0]
            .facets
            .iter()
            .find(|f| cadcraft_geom::point_in_polygon(&f.under_ring, built[0].frame.local(mid)))
            .expect("a facet over the rafter");
        let local = built[0].frame.local(mid);
        let foot = r.board.tilt.map_or(r.board.z.0, |[f, _]| plane(f, mid));
        assert!((foot - facet.under.at(local)).abs() < 2e-3, "{} foot {foot} vs facet {}", r.key, facet.under.at(local));
        let top = r.board.tilt.map_or(r.board.z.1, |[_, t]| plane(t, mid));
        assert!(top <= facet.under.at(local) + facet.lift + 1e-3 && top > foot, "{} top {top} above its facet", r.key);
        assert!(h.roof_notes().any(|n| n.of.framed == Framed::Dormer && n.text.contains("walls")));
    }
    // No dormer member stands in another one.
    let all: Vec<&Member> = h.members().collect();
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            if all[i].key.host.framed == Framed::Dormer || all[j].key.host.framed == Framed::Dormer {
                assert!(clash(&all[i].board, &all[j].board) < 4e-3, "{} is in {}", all[i].key, all[j].key);
            }
        }
    }
}

#[test]
fn dormer_roofs_are_framed_on_every_straight_bent_and_flat_main_roof() {
    for style in [
        RoofStyle::Gable,
        RoofStyle::Hip,
        RoofStyle::Shed,
        RoofStyle::HalfHip,
        RoofStyle::DutchGable,
        RoofStyle::Gambrel,
        RoofStyle::Mansard,
        RoofStyle::Flat,
    ] {
        let ats: &[Vec2] = if style == RoofStyle::Flat {
            &[Vec2::new(4.0, 2.0)]
        } else if matches!(style, RoofStyle::Gambrel | RoofStyle::Mansard) {
            &[Vec2::new(4.0, 0.3), Vec2::new(5.0, 0.3), Vec2::new(4.0, 1.0)]
        } else {
            &[Vec2::new(4.0, 1.0), Vec2::new(4.0, 1.5), Vec2::new(4.0, 2.0), Vec2::new(5.0, 1.0), Vec2::new(5.0, 1.5)]
        };
        for kind in [DormerKind::Gable, DormerKind::Hip, DormerKind::Shed] {
            let mut m = over(&SQUARE, House { style, pitch: 12.0, ..PLAIN });
            m = with_dormer(m, kind, &ats);
            let h = frame(&m);
            let rafters = dormer_members(&h, Rafter);
            assert!(!rafters.is_empty(), "{style:?} {kind:?}: no dormer rafters");
            // At the main roof's size and spacing: every dormer rafter is
            // the size of a rafter of the roof it stands in.
            let usual = of(&h, Framed::Roof, Rafter).first().map(|r| r.size.clone());
            assert!(
                usual.as_ref().is_some_and(|s| rafters.iter().all(|r| &r.size == s)),
                "{style:?} {kind:?}: {usual:?} vs {:?}",
                rafters.iter().map(|r| &r.size).collect::<Vec<_>>()
            );
            if kind == DormerKind::Gable {
                assert!(!dormer_members(&h, Ridge).is_empty(), "{style:?} gable: no ridge");
            } else if kind == DormerKind::Hip {
                assert!(!dormer_members(&h, Hip).is_empty(), "{style:?} hip: no hips");
            } else {
                assert!(kind == DormerKind::Shed, "{kind:?} is not framed in this test");
                assert!(dormer_members(&h, Ridge).is_empty() && dormer_members(&h, Hip).is_empty(), "{style:?} shed: no ridge or hips");
            }
        }
    }
}

/// On a bent main roof a shed dormer's rafters run from its eave to the main roof
/// in one piece each: one length for every rafter, never two short pieces split
/// at the bend of the roof under it. (A gable's rafters differ by place along
/// its valleys; a shed's single slope meets the main roof on one line.)
#[test]
fn dormer_rafters_on_a_bent_roof_run_eave_to_roof_in_one_piece() {
    for style in [RoofStyle::Gambrel, RoofStyle::Mansard] {
        let m = with_dormer(
            over(&SQUARE, House { style, pitch: 12.0, ..PLAIN }),
            DormerKind::Shed,
            &[Vec2::new(4.0, 0.3), Vec2::new(4.0, 1.0), Vec2::new(5.0, 0.3)],
        );
        let h = frame(&m);
        let rafters = dormer_members(&h, Rafter);
        assert!(rafters.len() >= 3, "{style:?}: {rafters:?}");
        let lengths: Vec<f64> = rafters.iter().map(|r| r.length).collect();
        assert!(lengths.iter().all(|l| (l - lengths[0]).abs() < 0.002), "{style:?}: rafters of one size: {lengths:?}");
        assert!(lengths[0] > 0.3, "{style:?}: a rafter of one piece, not a sliver at the bend, {lengths:?}");
    }
}

#[test]
fn curved_dormer_roofs_and_dormers_on_curved_roofs_have_no_frame_and_say_so() {
    let mut m = over(&SQUARE, House { pitch: 12.0, ..PLAIN });
    m = with_dormer(m, DormerKind::Arched, &[Vec2::new(4.0, 1.0)]);
    let h = frame(&m);
    assert!(h.dormer(ArchId(0)).is_none_or(|d| d.is_empty()), "a curved dormer roof has no members");
    assert!(
        h.roof_notes().any(|n| n.of.framed == Framed::Dormer && n.text.contains("curved") && n.text.contains("not framed")),
        "{:?}",
        h.roof_notes().map(|n| n.text.clone()).collect::<Vec<_>>()
    );
    let mut m = over(&SQUARE, House { style: RoofStyle::Curved, pitch: 12.0, ..PLAIN });
    m = with_dormer(m, DormerKind::Gable, &[Vec2::new(4.0, 0.3), Vec2::new(4.0, 0.5), Vec2::new(5.0, 0.3)]);
    let h = frame(&m);
    assert!(h.dormer(ArchId(0)).is_none_or(|d| d.is_empty()), "no frame on a curved main roof");
    assert!(
        h.roof_notes().any(|n| n.of.framed == Framed::Dormer && n.text.contains("curved")),
        "{:?}",
        h.roof_notes().map(|n| n.text.clone()).collect::<Vec<_>>()
    );
}

#[test]
fn a_house_without_a_dormer_has_no_dormer_members_and_no_dormer_note() {
    let h = frame(&over(&SQUARE, PLAIN));
    assert_eq!(h.members().filter(|m| m.key.host.framed == Framed::Dormer).count(), 0);
    assert!(!h.roof_notes().any(|n| n.of.framed == Framed::Dormer || n.text.contains("dormers")));
}

#[test]
fn dormer_member_names_stay_when_another_wall_moves() {
    let mut m = over(&SQUARE, House { pitch: 12.0, ..PLAIN });
    m.push_dormer(Dormer { at: Vec2::new(4.0, 1.0), width: 2.0, wall_height: 0.6, pitch: 6.0, window_height: 0.48, ..Dormer::of(DormerKind::Gable) });
    let keys = |h: &HouseFrame| h.members().filter(|x| x.key.host.framed == Framed::Dormer).map(|x| x.key.to_string()).collect::<Vec<_>>();
    let before = keys(&frame(&m));
    assert!(!before.is_empty());
    m.walls[4].start.x += 0.5;
    m.walls[4].end.x += 0.5;
    assert_eq!(keys(&frame(&m)), before, "the dormer's pieces keep their names");
}
