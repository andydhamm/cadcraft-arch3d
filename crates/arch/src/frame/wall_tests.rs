//! What must hold for the frame of every wall, on houses with every kind of corner, opening and slope.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{
    ArchId, CornerLayout, FrameSettings, HeaderKind, HeaderSide, JunctionLayout, LumberSize, LumberStandard, Opening, OpeningFraming, OpeningKind,
    OpeningTop, RoofDirective, Wall, WallFraming, WallSplit,
};
use cadcraft_geom::Vec2;

use super::{HouseFrame, Member, MemberRole, Place, unframed};
use crate::boards::Board;
use crate::drawn::{every_way, turned};
use crate::join::polygon_area;
use MemberRole::{Backing, Blocking, Corner, Cripple, Filler, Header, King, Plate, Sill, Stud, Trimmer};

pub(super) fn at(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

/// A house with outside walls round `corners`, its frame switched on.
pub(super) fn round(corners: &[(f64, f64)]) -> ArchModel {
    let mut m = ArchModel { frame: Some(FrameSettings { enabled: true, whole: true, ..Default::default() }), ..Default::default() };
    for (i, (x, y)) in corners.iter().enumerate() {
        let (p, q) = corners[(i + 1) % corners.len()];
        m.push_wall(Wall { height: 2.7, ..Wall::new(at(*x, *y), at(p, q), 0.2) });
    }
    m
}

pub(super) fn square() -> ArchModel {
    round(&[(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)])
}

pub(super) fn inside(m: &mut ArchModel, a: (f64, f64), b: (f64, f64)) -> ArchId {
    m.push_wall(Wall { exterior: false, height: 2.7, wall_type: "Interior".into(), ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.1) })
}

pub(super) fn window(wall: usize, offset: f64, width: f64) -> Opening {
    Opening { host: ArchId(wall as u32), offset, width, height: 1.2, sill: 0.9, kind: OpeningKind::Window, ..Default::default() }
}

pub(super) fn door(wall: usize, offset: f64, width: f64) -> Opening {
    Opening { host: ArchId(wall as u32), offset, width, height: 2.05, ..Default::default() }
}

/// A garage door, windows at a corner, an inside door, a wall that ends on another and one between two.
fn everyday() -> ArchModel {
    let mut m = square();
    inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    inside(&mut m, (3.0, 3.0), (3.0, 6.0));
    for o in [
        Opening { kind: OpeningKind::GarageDoor, width: 4.9, height: 2.1, ..door(0, 3.2, 1.0) },
        window(0, 7.29, 1.0),
        window(1, 0.71, 1.0),
        window(1, 4.5, 1.8),
        door(4, 1.2, 0.8),
        window(2, 2.0, 0.6),
        Opening { sill: 0.1, ..window(2, 5.0, 1.5) },
    ] {
        m.push_opening(o);
    }
    m
}

/// Two gables with a window that follows the roof, a wall inside.
pub(super) fn gabled() -> ArchModel {
    let mut m = square();
    for i in [1, 3] {
        m.walls[i].roof_directive = RoofDirective::Gable;
    }
    inside(&mut m, (4.0, 0.0), (4.0, 6.0));
    let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    m.push_opening(window(1, 3.0, 1.2));
    m.push_opening(Opening { top: OpeningTop::Roof, roof_offset: 0.2, ..window(3, 2.0, 1.0) });
    m.push_opening(Opening { top: OpeningTop::Roof, roof_offset: 0.2, ..window(3, 4.4, 0.8) });
    m
}

/// Corners that are not square, and a wall across another one.
fn askew() -> ArchModel {
    let mut m = round(&[(0.0, 0.0), (5.0, 0.0), (7.0, 1.4), (7.0, 5.0), (2.0, 7.0), (-1.0, 4.0)]);
    inside(&mut m, (3.0, 0.0), (3.4, 6.44));
    inside(&mut m, (0.5, 3.0), (7.0, 3.3));
    m.push_opening(window(1, 1.2, 1.0));
    m
}

/// A corner that turns inwards, three walls at one point, two walls in one line, a low wall.
fn wings() -> ArchModel {
    let mut m = round(&[(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (10.0, 4.0), (5.0, 4.0), (5.0, 8.0), (0.0, 8.0)]);
    inside(&mut m, (5.0, 0.0), (5.0, 4.0));
    let low = inside(&mut m, (0.0, 4.0), (3.0, 4.0));
    m.walls.iter_mut().filter(|w| w.id == low).for_each(|w| w.height = 1.0);
    m
}

fn houses() -> Vec<(&'static str, ArchModel)> {
    let mut out = vec![
        ("everyday", everyday()),
        ("gabled", gabled()),
        ("askew", askew()),
        ("wings", wings()),
        ("low", super::fit_tests::low()),
        ("el", super::fit_tests::el(true)),
        ("shed", super::fit_tests::shed()),
        ("storeys", super::fit_tests::storeys(3.0, 2.7)),
        ("bay", super::fit_tests::bay()),
        ("garage", super::fit_tests::garage(3.0, 0.0, 2.7)),
        ("garage back", super::fit_tests::garage(3.0, 0.5, 2.7)),
        ("part", super::fit_tests::part()),
    ];
    // Every option at once, and the other lumber.
    for (name, standard, wall, round) in [
        ("metric", LumberStandard::Metric, WallFraming::default(), OpeningFraming::default()),
        (
            "own",
            LumberStandard::NorthAmerican,
            WallFraming {
                stud_spacing: Some(0.6),
                top_plates: Some(1),
                corner: Some(CornerLayout::TwoAndClips),
                junction: Some(JunctionLayout::Ladder),
                blocking: Some(true),
                bearing: Some(true),
                ..Default::default()
            },
            OpeningFraming {
                king_studs: Some(2),
                trimmers: Some(2),
                header_side: Some(HeaderSide::Middle),
                header_plies: Some(1),
                ..Default::default()
            },
        ),
    ] {
        for base in [everyday(), gabled(), askew(), wings()] {
            let mut m = base;
            m.frame = Some(FrameSettings { enabled: true, standard, ..Default::default() });
            m.walls.iter_mut().for_each(|w| w.framing = Some(Box::new(wall.clone())));
            m.openings.iter_mut().for_each(|o| o.framing = Some(Box::new(round.clone())));
            out.push((name, m));
        }
    }
    out
}

pub(super) fn members(m: &ArchModel) -> Vec<Member> {
    let frame = HouseFrame::make(m, None);
    m.walls.iter().filter_map(|w| frame.wall(w.id)).flat_map(|f| f.iter().cloned()).collect()
}

pub(super) fn on(m: &ArchModel, wall: usize) -> Vec<Member> {
    HouseFrame::make(m, None).wall(m.walls[wall].id).expect("framed").to_vec()
}

pub(super) fn of(list: &[Member], role: MemberRole) -> Vec<&Member> {
    list.iter().filter(|x| x.key.role == role).collect()
}

pub(super) fn count(list: &[Member], role: MemberRole) -> usize {
    of(list, role).len()
}

/// The heights of the foot and the top of `b` over `p`.
pub(super) fn heights(b: &Board, p: Vec2) -> (f64, f64) {
    let z = |[a, c, d]: [f64; 3]| a * p.x + c * p.y + d;
    b.tilt.map_or(b.z, |[foot, top]| (z(foot), z(top)))
}

/// Both extents of a member along its wall, and along the wall's left.
pub(super) fn along(m: &ArchModel, x: &Member) -> ((f64, f64), (f64, f64)) {
    let w = m.wall(x.key.host.id).expect("its wall");
    let dir = (w.end - w.start).normalized();
    let ends =
        |d: Vec2| x.board.ring.iter().map(|p| (*p - w.start).dot(d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    (ends(dir), ends(dir.perp()))
}

/// The part of the ring `a` inside the ring `b`; both are counter-clockwise and bend outwards.
fn common(a: &[Vec2], b: &[Vec2]) -> Vec<Vec2> {
    let mut out = a.to_vec();
    for (p, q) in b.iter().zip(b.iter().cycle().skip(1)) {
        let off = |v: Vec2| (*q - *p).normalized().cross(v - *p);
        let from = std::mem::take(&mut out);
        for (v, w) in from.iter().zip(from.iter().cycle().skip(1)) {
            let (d, e) = (off(*v), off(*w));
            if d >= 0.0 {
                out.push(*v);
            }
            if (d >= 0.0) != (e >= 0.0) {
                out.push(v.lerp(*w, d / (d - e)));
            }
        }
    }
    out
}

/// How thick the part of the plan is that both members cover, and how far one stands in the other upright.
fn shared(a: &Board, b: &Board) -> (f64, f64) {
    let ring = common(&a.ring, &b.ring);
    if ring.len() < 3 {
        return (0.0, 0.0);
    }
    let round: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(p, q)| p.dist(*q)).sum();
    let mid = ring.iter().fold(Vec2::ZERO, |s, p| s + *p) / ring.len() as f64;
    let deep = |p: Vec2| {
        let ((f, t), (g, u)) = (heights(a, p), heights(b, p));
        t.min(u) - f.max(g)
    };
    let deepest = ring.iter().copied().chain([mid]).map(deep).fold(f64::NEG_INFINITY, f64::max);
    (2.0 * polygon_area(&ring).abs() / round.max(1e-9), deepest)
}

#[test]
fn no_two_members_stand_in_each_other() {
    for (name, m) in houses() {
        for (k, m) in every_way(&m).into_iter().chain([m]).enumerate() {
            let all = members(&m);
            let boxes: Vec<_> = all
                .iter()
                .map(|x| {
                    x.board.ring.iter().fold((Vec2::new(1e9, 1e9), Vec2::new(-1e9, -1e9)), |(a, b), p| {
                        (at(a.x.min(p.x), a.y.min(p.y)), at(b.x.max(p.x), b.y.max(p.y)))
                    })
                })
                .collect();
            for (i, a) in all.iter().enumerate() {
                for (j, b) in all.iter().enumerate().skip(i + 1) {
                    let ((p, q), (r, s)) = (boxes[i], boxes[j]);
                    if p.x > s.x || r.x > q.x || p.y > s.y || r.y > q.y {
                        continue;
                    }
                    let (thick, deep) = shared(&a.board, &b.board);
                    assert!(!(thick > 1e-3 && deep > 1e-3), "{name} {k}: {} is {thick:.4} by {deep:.4} in {}", a.key, b.key);
                }
            }
        }
    }
}

/// Whether some member of `all` has its top (or its foot) where `x` has its foot (or its top).
fn borne(x: &Member, all: &[Member], foot: bool) -> bool {
    all.iter().filter(|y| y.key != x.key).any(|y| {
        let ring = common(&x.board.ring, &y.board.ring);
        ring.len() >= 3
            && ring.iter().any(|p| {
                let (mine, other) = (heights(&x.board, *p), heights(&y.board, *p));
                (if foot { mine.0 - other.1 } else { other.0 - mine.1 }).abs() < 1.5e-3
            })
    })
}

/// Whether a member that lies between others touches one at `u`, one of its two ends.
fn held(m: &ArchModel, x: &Member, all: &[Member], u: f64) -> bool {
    let z = (heights(&x.board, x.board.ring[0]).0, heights(&x.board, x.board.ring[1]).1);
    all.iter().filter(|y| y.key != x.key && y.key.host == x.key.host).any(|y| {
        let ((a, b), _) = along(m, y);
        let (foot, top) = heights(&y.board, y.board.ring[0]);
        (a - u).abs().min((b - u).abs()) < 1.5e-3 && foot < z.1 && top > z.0
    })
}

#[test]
fn no_member_floats() {
    for (name, m) in houses() {
        let all = members(&m);
        let frame = HouseFrame::make(&m, None);
        // The foot of every storey stands on the boards of its floor, or on the ground.
        let floors: Vec<f64> = m.levels.iter().map(|l| l.elevation).chain([0.0]).filter(|z| *z == 0.0 || frame.joists(1).is_some()).collect();
        for x in &all {
            let ((from, to), _) = along(&m, x);
            let foot = x.key.role == Plate && floors.iter().any(|z| (x.board.z.0 - z).abs() < 1e-9);
            let ok = match x.key.role {
                Stud | Corner | Backing | King | Cripple => borne(x, &all, true) && borne(x, &all, false),
                Trimmer => borne(x, &all, true),
                Header => [from, to].into_iter().all(|u| held(&m, x, &all, u)) || borne(x, &all, true),
                Sill | Blocking | Filler => [from, to].into_iter().all(|u| held(&m, x, &all, u)) || borne(x, &all, true),
                _ => foot || borne(x, &all, true),
            };
            assert!(ok, "{name}: {} at {from:.3} to {to:.3}, {:?}", x.key, x.board.z);
        }
        assert!(all.len() > 100, "{name}");
    }
}

#[test]
fn nothing_stands_in_an_opening_or_past_its_wall() {
    for (name, m) in houses() {
        for m in [turned(&m, |_| true), m] {
            for x in members(&m) {
                let w = m.wall(x.key.host.id).expect("its wall");
                let ((from, to), (lo, hi)) = along(&m, &x);
                assert!(lo >= -w.thickness / 2.0 + 0.005 - 1e-6 && hi <= w.thickness / 2.0 - 0.005 + 1e-6, "{name}: {} {lo} {hi}", x.key);
                // It ends in its own wall or in one it meets.
                let holds = |v: &Wall, p: Vec2| {
                    let (dir, half) = ((v.end - v.start).normalized(), v.thickness / 2.0 + 1e-6);
                    let (u, off) = ((p - v.start).dot(dir), dir.cross(p - v.start));
                    (-half..=v.start.dist(v.end) + half).contains(&u) && off.abs() <= half
                };
                assert!(x.board.ring.iter().all(|p| m.walls.iter().any(|v| holds(v, *p))), "{name}: {} {from} {to}", x.key);
                for o in m.openings.iter().filter(|o| o.host == w.id && o.top != OpeningTop::Roof) {
                    let mid = (from + to) / 2.0;
                    let within = to.min(o.offset + o.width / 2.0 + 0.04) - from.max(o.offset - o.width / 2.0 - 0.04);
                    let (foot, top) = heights(&x.board, w.start + (w.end - w.start).normalized() * mid);
                    let high = top.min(o.sill + o.height + 0.01) - foot.max(o.sill);
                    assert!(!(within > 1e-3 && high > 1e-3), "{name}: {} {within:.3} by {high:.3} in o{}", x.key, o.id.0);
                }
            }
        }
    }
}

/// The frame of a house is the same whichever way its walls were drawn, but for the studs of the layout: those are
/// measured from the start of each wall.
#[test]
fn a_wall_drawn_the_other_way_has_the_same_frame() {
    let places = |m: &ArchModel| {
        let laid = |x: &&Member| !matches!(x.key.role, Stud | Cripple | Blocking);
        let mm = |v: f64| (v * 1000.0).round() as i64;
        let list = members(m);
        let mut out: Vec<_> = list
            .iter()
            .filter(laid)
            .map(|x| {
                let mut ring: Vec<_> = x.board.ring.iter().map(|p| (mm(p.x), mm(p.y))).collect();
                ring.sort_unstable();
                (x.key.role, x.size.to_string(), ring, mm(x.length))
            })
            .collect();
        out.sort();
        out
    };
    let near = |a: i64, b: i64| (a - b).abs() <= 1;
    for (name, m) in houses() {
        let first = places(&m);
        for (k, turned) in every_way(&m).iter().enumerate() {
            let mut other = places(turned);
            assert_eq!(other.len(), first.len(), "{name} {k}");
            for a in &first {
                let round = |ring: &[(i64, i64)]| a.2.iter().all(|p| ring.iter().any(|q| near(p.0, q.0) && near(p.1, q.1)));
                let same = other.iter().position(|b| a.0 == b.0 && a.1 == b.1 && near(a.3, b.3) && round(&b.2));
                other.swap_remove(same.unwrap_or_else(|| panic!("{name} {k}: {a:?}")));
            }
        }
    }
}

#[test]
fn studs_are_boards_one_can_buy_at_their_distance_from_the_start() {
    let m = everyday();
    let (outer, inner) = (on(&m, 0), on(&m, 5));
    for (list, name, deep) in [(&outer, "2x6", 0.14), (&inner, "2x4", 0.089)] {
        for x in list.iter().filter(|x| !matches!(x.key.role, Header | Filler)) {
            assert_eq!(x.size.to_string(), name, "{}", x.key);
        }
        for x in list.iter().filter(|x| x.key.role != Header && x.key.role != Filler) {
            let (_, (lo, hi)) = along(&m, x);
            assert!((hi - lo - deep).abs() < 1e-9, "{}", x.key);
        }
    }
    // On the inner side of an outside wall there is room for its finish, in the middle of an inside one.
    let (_, (lo, hi)) = along(&m, &outer[0]);
    assert!((0.1 - hi - 0.013).abs() < 1e-9 && lo > -0.1 + 0.01, "{lo} {hi}");
    let (_, (lo, hi)) = along(&m, &inner[0]);
    assert!((lo + hi).abs() < 1e-9);
    // A plain wall: 16 inches between the middles, the first one that far from the start of the frame.
    let m = square();
    for k in 0..4 {
        let list = on(&m, k);
        // The frame starts with its foot plate; the upper top plate can go on over the next wall.
        let foot = |x: &&Member| x.key.role == Plate && x.board.z.0 < 1e-9;
        let start = list.iter().filter(foot).map(|x| along(&m, x).0.0).fold(f64::INFINITY, f64::min);
        for x in of(&list, Stud) {
            let ((a, b), _) = along(&m, x);
            let steps = ((a + b) / 2.0 - start) / 0.4064;
            assert!((steps - steps.round()).abs() < 1e-6 && steps > 0.5, "{} {steps}", x.key);
        }
        assert!(count(&list, Stud) >= 12);
    }
}

#[test]
fn no_wall_is_without_a_stud_for_longer_than_the_layout_says() {
    for (name, m) in houses() {
        let step = m.frame.as_ref().expect("framed").layout().stud_spacing;
        for (k, w) in m.walls.iter().enumerate() {
            let step = w.framing.as_ref().and_then(|f| f.stud_spacing).unwrap_or(step);
            let list = on(&m, k);
            // At a height with neither opening nor header in the way.
            let mut mids: Vec<f64> = list
                .iter()
                .filter(|x| x.board.along == Vec2::ZERO && x.board.z.0 < 0.05)
                .map(|x| along(&m, x).0)
                .map(|(a, b)| (a + b) / 2.0)
                .collect();
            mids.sort_by(f64::total_cmp);
            for gap in mids.windows(2) {
                let mid = (gap[0] + gap[1]) / 2.0;
                let open = m.openings.iter().any(|o| o.host == w.id && (o.offset - mid).abs() < o.width / 2.0 + 0.06 && o.sill < 0.2);
                let crossed = name == "askew" || w.framing.as_ref().is_some_and(|f| f.junction.is_some());
                assert!(open || crossed || gap[1] - gap[0] <= step + 0.05, "{name} w{k}: {gap:?}");
            }
        }
    }
}

#[test]
fn a_corner_has_three_studs_or_two_and_another_wall_one_on_each_side() {
    let mut m = square();
    inside(&mut m, (4.0, 0.0), (4.0, 6.0));
    // One corner: the pieces round it, of both walls.
    let round_corner = |m: &ArchModel, role| {
        let near = |x: &Member| x.board.ring[0].dist(at(8.0, 0.0)) < 0.4;
        members(m).iter().filter(|x| x.key.role == role && near(x)).count()
    };
    assert_eq!(round_corner(&m, Corner), 3);
    let backing = on(&m, 0);
    let sides: Vec<f64> = of(&backing, Backing).iter().map(|x| along(&m, x).0).map(|(a, b)| (a + b) / 2.0).collect();
    assert_eq!(sides.len(), 2);
    assert!(sides[0] < 4.0 - 0.04 && sides[1] > 4.0 + 0.04 && sides[1] - sides[0] < 0.2, "{sides:?}");
    let own = WallFraming { corner: Some(CornerLayout::TwoAndClips), junction: Some(JunctionLayout::Ladder), ..Default::default() };
    // One of the two walls asks for it, whichever of them runs on.
    for k in [0, 1, 4] {
        m.walls.iter_mut().for_each(|w| w.framing = None);
        m.walls[k].framing = Some(Box::new(own.clone()));
        assert_eq!(round_corner(&m, Corner), if k == 4 { 3 } else { 2 }, "w{k}");
        assert_eq!(count(&on(&m, 0), Blocking) > 0, k != 1, "w{k}");
    }
    let ladder = on(&m, 0);
    assert!(count(&ladder, Blocking) >= 3 && count(&ladder, Backing) == 2);
    for x in of(&ladder, Blocking) {
        let ((a, b), _) = along(&m, x);
        assert!(a < 3.95 && b > 4.05 && x.board.along != Vec2::ZERO);
    }
}

#[test]
fn walls_in_one_line_or_across_each_other_share_no_space() {
    // Two in one line with a third against their joint: it stops at their side, and both have a stud for it.
    let m = wings();
    let (left, right, third) = (on(&m, 0), on(&m, 1), on(&m, 7));
    let near = |list: &[Member]| list.iter().filter(|x| x.board.along == Vec2::ZERO && x.board.ring[0].dist(at(5.0, 0.0)) < 0.25).count();
    assert!(near(&left) >= 2 && near(&right) >= 2);
    // But for its upper top plate, which lies over both of them.
    let upper = |x: &&Member| x.key.role == Plate && x.board.z.1 > 2.7 - 1e-6;
    let lowest =
        |upper_one: bool| third.iter().filter(|x| upper(x) == upper_one).flat_map(|x| x.board.ring.iter().map(|p| p.y)).fold(f64::INFINITY, f64::min);
    assert!((lowest(false) - 0.087).abs() < 1e-6 && (lowest(true) + 0.053).abs() < 1e-6, "{} {}", lowest(false), lowest(true));
    // Of two walls that cross the first runs on, the other is in two parts; only its upper top plate goes across, in
    // a gap of the first one's.
    let mut m = ArchModel { frame: Some(FrameSettings { enabled: true, ..Default::default() }), ..Default::default() };
    let first = inside(&mut m, (0.0, 0.0), (6.0, 0.0));
    let second = inside(&mut m, (3.0, -2.0), (3.0, 2.0));
    let frame = HouseFrame::make(&m, None);
    let plates = |id| frame.wall(id).expect("framed").iter().filter(|x| x.key.role == Plate).count();
    assert_eq!((plates(first), plates(second)), (4, 5));
}

#[test]
fn headers_grow_with_the_opening_and_fill_the_wall() {
    let header = |width: f64, standard| {
        let mut m = square();
        m.frame = Some(FrameSettings { enabled: true, standard, ..Default::default() });
        m.walls.iter_mut().for_each(|w| w.height = 3.0);
        m.push_opening(door(0, 4.0, width));
        on(&m, 0)
    };
    for (width, name, plies) in [(0.9, "2x8", 2), (1.2192, "2x8", 2), (1.8, "2x10", 2), (3.0, "2x12", 2), (4.9, "LVL 1-3/4x11-7/8", 3)] {
        let list = header(width, LumberStandard::NorthAmerican);
        let boards = of(&list, Header);
        assert_eq!((boards.len(), boards[0].size.to_string().as_str()), (plies, name), "{width}");
        // Side by side, with what fills the rest, they are as deep as the studs.
        let deep: f64 = boards.iter().map(|x| x.size.width).sum::<f64>() + of(&list, Filler).iter().map(|x| x.size.width).sum::<f64>();
        assert!((deep - 0.14).abs() < 0.005, "{width}: {deep}");
        // They rest on the trimmers and end at the studs of full height.
        let trimmers = of(&list, Trimmer);
        let each = if width > 2.44 { 2 } else { 1 };
        assert_eq!((trimmers.len(), count(&list, King)), (2 * each, 2));
        assert!((boards[0].length - (width + 0.08 + 2.0 * each as f64 * 0.038)).abs() < 1e-6);
        assert!(trimmers.iter().all(|t| (t.board.z.1 - boards[0].board.z.0).abs() < 1e-9));
    }
    let metric = header(1.8, LumberStandard::Metric);
    assert_eq!((count(&metric, Header), of(&metric, Header)[0].size.to_string().as_str()), (2, "45x220"));
}

#[test]
fn a_header_lies_flat_inside_and_on_edge_where_the_wall_carries_something() {
    let mut m = everyday();
    let flat = on(&m, 4);
    assert_eq!(of(&flat, Header).iter().map(|x| x.size.to_string()).collect::<Vec<_>>(), ["2x4"]);
    assert!((of(&flat, Header)[0].board.z.1 - of(&flat, Header)[0].board.z.0 - 0.038).abs() < 1e-9);
    m.walls[4].framing = Some(Box::new(WallFraming { bearing: Some(true), ..Default::default() }));
    let edge = on(&m, 4);
    assert_eq!((count(&edge, Header), of(&edge, Header)[0].size.to_string().as_str()), (2, "2x8"));
    m.walls[0].framing = Some(Box::new(WallFraming { bearing: Some(false), ..Default::default() }));
    assert!(of(&on(&m, 0), Header).iter().all(|x| x.size.to_string() == "2x6"));
}

#[test]
fn a_header_lies_on_the_side_it_is_asked_for() {
    let outer = |side| {
        let mut m = square();
        m.push_opening(Opening { framing: Some(Box::new(OpeningFraming { header_side: side, ..Default::default() })), ..door(0, 4.0, 0.9) });
        let list = on(&m, 0);
        // Outside is at the right of the wall, which runs round the house to the left.
        let ends = of(&list, Header).iter().map(|x| along(&m, x).1).fold((1.0, -1.0), |(a, b): (f64, f64), (c, d)| (a.min(c), b.max(d)));
        (ends.0 + 0.053, 0.087 - ends.1, count(&list, Filler))
    };
    let near = |v: f64, want: f64| (v - want).abs() < 1e-9;
    let (out, inn, fillers) = outer(None);
    assert!(near(out, 0.0) && near(inn, 0.064) && fillers == 1, "{out} {inn}");
    let (out, inn, fillers) = outer(Some(HeaderSide::Inside));
    assert!(near(out, 0.064) && near(inn, 0.0) && fillers == 1, "{out} {inn}");
    let (out, inn, fillers) = outer(Some(HeaderSide::Middle));
    assert!(near(out, 0.032) && near(inn, 0.032) && fillers == 2, "{out} {inn}");
}

#[test]
fn what_does_not_fit_gives_way_and_is_said() {
    let mut m = square();
    m.walls.iter_mut().for_each(|w| w.height = 2.4);
    // 2.4 less two plates and the 2.17 of the hole leaves 154 mm.
    m.push_opening(Opening { height: 2.16, ..door(0, 4.0, 1.8) });
    let frame = HouseFrame::make(&m, None);
    let list = frame.wall(ArchId(0)).expect("framed").to_vec();
    assert_eq!(of(&list, Header)[0].size.to_string(), "2x6");
    let notes: Vec<_> = frame.notes().collect();
    assert!(notes.len() == 1 && notes[0].opening == Some(ArchId(0)), "{notes:?}");
    assert!(notes[0].text.contains("2x6") && notes[0].text.contains("2x10 does not fit"), "{notes:?}");
    // A door as high as the wall: no header, and nothing in the door.
    m.openings[0].height = 2.35;
    let frame = HouseFrame::make(&m, None);
    assert_eq!(count(frame.wall(ArchId(0)).expect("framed"), Header), 0);
    assert!(frame.notes().any(|n| n.text.contains("no header")));
    // A stud too deep for its wall.
    m.walls[1].framing = Some(Box::new(WallFraming { stud: LumberSize::named("2x8"), ..Default::default() }));
    let frame = HouseFrame::make(&m, None);
    assert_eq!(frame.stud(ArchId(1)).map(ToString::to_string).as_deref(), Some("2x6"));
    assert!(frame.notes().any(|n| n.wall == ArchId(1) && n.opening.is_none() && n.text.contains("2x8")));
    assert!(frame.notes().all(|n| !["safe", "sized", "passes", "load"].iter().any(|w| n.text.contains(w))));
}

#[test]
fn a_thin_wall_gets_smaller_studs_and_a_thinner_one_none() {
    let mut m = square();
    let thin = |m: &mut ArchModel, t: f64| {
        m.walls[0].thickness = t;
        (unframed(m, &m.walls[0]), HouseFrame::make(m, None).stud(ArchId(0)).map(ToString::to_string))
    };
    assert_eq!(thin(&mut m, 0.15), (None, Some("2x4".into())));
    assert_eq!(thin(&mut m, 0.112), (None, Some("2x4".into())));
    assert_eq!(thin(&mut m, 0.11), (Some("thin"), None));
    m.walls[0].exterior = false;
    assert_eq!(thin(&mut m, 0.1), (None, Some("2x4".into())));
    assert_eq!(thin(&mut m, 0.098), (Some("thin"), None));
    m.frame.as_mut().expect("framed").standard = LumberStandard::Metric;
    assert_eq!(thin(&mut m, 0.1), (None, Some("45x70".into())));
}

#[test]
fn trimmers_and_studs_of_full_height_are_as_many_as_asked_for() {
    let mut m = square();
    let own = OpeningFraming { king_studs: Some(2), trimmers: Some(3), ..Default::default() };
    m.push_opening(Opening { framing: Some(Box::new(own)), ..door(0, 4.0, 1.5) });
    let list = on(&m, 0);
    assert_eq!((count(&list, King), count(&list, Trimmer)), (4, 6));
    m.openings[0].framing = Some(Box::new(OpeningFraming { king_studs: Some(0), trimmers: Some(0), ..Default::default() }));
    let list = on(&m, 0);
    assert_eq!((count(&list, King), count(&list, Trimmer)), (0, 0));
}

#[test]
fn openings_close_together_share_what_there_is_room_for() {
    // The space between the two holes, the studs in it, and the boards of both headers.
    for (space, kings, trimmers, headers) in [(0.2, 2, 2, 4), (0.12, 1, 2, 4), (0.08, 0, 2, 4), (0.05, 0, 1, 2)] {
        let mut m = square();
        let half = 0.45 + 0.04;
        m.push_opening(window(0, 4.0 - half - space / 2.0, 0.9));
        m.push_opening(window(0, 4.0 + half + space / 2.0, 0.9));
        let list = on(&m, 0);
        let between = |role| of(&list, role).iter().filter(|x| (along(&m, x).0.0 - 4.0).abs() < 0.12 + space / 2.0).count();
        assert_eq!((between(King), between(Trimmer), count(&list, Header)), (kings, trimmers, headers), "{space}");
    }
}

/// A door with a window over it and one beside it, all in one frame.
#[test]
fn a_window_over_a_door_keeps_a_board_between_them() {
    let mut m = square();
    m.walls.iter_mut().for_each(|w| w.height = 3.4);
    m.push_opening(door(0, 4.0, 1.0));
    m.push_opening(Opening { sill: 2.3, height: 0.5, ..window(0, 4.0, 1.0) });
    let list = on(&m, 0);
    let boards = |z: f64| list.iter().filter(|x| x.board.along != Vec2::ZERO && x.board.z.0 < z && x.board.z.1 > z).count();
    assert!(boards(2.28) >= 1 && boards(1.0) == 0 && boards(2.5) == 0, "one board carries the window, nothing crosses the door");
    assert_eq!(count(&list, Trimmer), 2, "one on each side of both");
    let top = of(&list, Header).iter().map(|x| x.board.z.1).fold(0.0, f64::max);
    assert!(top > 2.9);
}

#[test]
fn a_gable_has_plates_along_the_slope_and_studs_cut_to_it() {
    let m = gabled();
    let list = on(&m, 1);
    let tops: Vec<f64> = of(&list, Stud).iter().map(|x| x.length).collect();
    assert!(tops.iter().copied().fold(0.0, f64::max) > tops.iter().copied().fold(9.0, f64::min) + 0.8, "{tops:?}");
    for x in of(&list, Stud) {
        let tilt = x.board.tilt.expect("cut to the slope");
        assert!(tilt[0][0].abs() + tilt[0][1].abs() < 1e-9 && tilt[1][1].abs() > 0.1, "level at its foot, sloped at its top");
    }
    // The plates of a level stretch are as thick as those of a sloped one.
    for x in of(&list, Plate) {
        assert!((x.size.width - 0.038).abs() < 1e-9 && x.size.to_string() == "2x6", "{}", x.key);
    }
    // A window under the roof has a board along its top.
    let raked = on(&m, 3);
    assert!(of(&raked, Header).iter().all(|x| x.board.tilt.is_some()) && count(&raked, Header) >= 2);
}

#[test]
fn a_wall_with_glass_over_it_is_framed_up_to_the_glass() {
    let mut m = square();
    let over = |upper: &str| WallSplit { height: 1.0, upper: upper.into(), ..Default::default() };
    m.walls[0].split = Some(over("Glass"));
    let top = on(&m, 0).iter().map(|x| x.board.z.1).fold(0.0, f64::max);
    assert!((top - 1.0).abs() < 1e-9, "{top}");
    // With a thinner wall over it the studs fit in both.
    let mut split = over("Exterior");
    split.upper_thickness = 0.12;
    m.walls[0].split = Some(split);
    assert_eq!(on(&m, 0)[0].size.to_string(), "2x4");
}

#[test]
fn a_frame_stops_at_a_wall_without_studs() {
    let mut m = square();
    m.walls[1].cast = Some(Default::default());
    let far = on(&m, 0).iter().map(|x| along(&m, x).0.1).fold(0.0, f64::max);
    assert!((far - 7.9).abs() < 1e-6, "at the face of the concrete, not in it: {far}");
}

#[test]
fn blocking_stands_half_way_up_only_when_asked_for() {
    let mut m = everyday();
    assert_eq!(count(&members(&m), Blocking), 0);
    m.walls[4].framing = Some(Box::new(WallFraming { blocking: Some(true), ..Default::default() }));
    let list = on(&m, 4);
    assert!(count(&list, Blocking) > 10);
    assert!(of(&list, Blocking).iter().all(|x| (x.board.z.0 - 1.33).abs() < 0.1), "about half of 2.7");
}

/// Numbers no drawing should hold: no panic, no member that is not finite, and never too many.
#[test]
fn hostile_walls_and_openings_give_a_finite_frame() {
    let settle = |m: &ArchModel, what: (i32, f64)| {
        for x in members(m) {
            let heights = [x.length, x.board.z.0, x.board.z.1];
            assert!(x.board.ring.iter().all(|p| p.is_finite()) && heights.iter().all(|v| v.is_finite()), "{what:?}: {x:?}");
        }
    };
    for bad in [f64::NAN, f64::INFINITY, -1.0, 0.0, 1e300, 1e-300] {
        for part in 0..9 {
            let mut m = everyday();
            match part {
                0 => m.walls[0].end.x = bad,
                1 => m.walls[0].thickness = bad,
                2 => m.walls[0].height = bad,
                3 => m.openings[0].width = bad,
                4 => m.openings[0].offset = bad,
                5 => m.openings[0].height = bad,
                6 => m.openings[1].sill = bad,
                7 => m.walls[0].framing = Some(Box::new(WallFraming { stud_spacing: Some(bad), ..Default::default() })),
                _ => m.walls[0].framing = Some(Box::new(WallFraming { stud: Some(LumberSize::new(bad, bad)), ..Default::default() })),
            }
            settle(&m, (part, bad));
        }
    }
    // A wall as long as a town: the list of its pieces has an end, and the reply says so.
    let mut m = square();
    m.walls[0].end.x = 9000.0;
    let frame = HouseFrame::make(&m, None);
    assert!(frame.wall(ArchId(0)).expect("framed").len() <= super::MOST);
    assert!(frame.notes().any(|n| n.text.contains("stops at")));
    // The same wall twice, two walls folded onto each other, and openings on top of one another.
    let mut m = everyday();
    let twin = m.walls[0].clone();
    m.push_wall(twin);
    inside(&mut m, (8.0, 0.0), (0.0, 0.1));
    for _ in 0..5 {
        m.push_opening(window(0, 3.0, 1.0));
    }
    settle(&m, (9, 0.0));
}

#[test]
fn the_place_of_a_stud_beside_an_opening_is_that_of_the_opening() {
    let list = on(&everyday(), 0);
    for x in of(&list, Trimmer).into_iter().chain(of(&list, Header)) {
        assert!(matches!(x.key.place, Place::Opening(..)), "{}", x.key);
    }
    let flat = OpeningFraming { header_kind: Some(HeaderKind::Flat), header_plies: Some(2), ..Default::default() };
    let mut m = square();
    m.push_opening(Opening { framing: Some(Box::new(flat)), ..door(0, 4.0, 0.9) });
    let list = on(&m, 0);
    let z: Vec<f64> = of(&list, Header).iter().map(|x| x.board.z.0).collect();
    assert!(z.len() == 2 && (z[1] - z[0] - 0.038).abs() < 1e-9, "one on the other: {z:?}");
}
