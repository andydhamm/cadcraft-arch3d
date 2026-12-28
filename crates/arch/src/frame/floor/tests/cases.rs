//! Houses whose floors are framed in pieces, on other supports than a plain rectangle has, or round holes that are
//! not square to the joists.

use cadcraft_doc::arch::curve::OvalArc;

use super::*;
use crate::frame::wall_tests::window;

fn members(m: &ArchModel) -> Vec<Member> {
    HouseFrame::make(m, None).members().cloned().collect()
}

fn said(m: &ArchModel) -> Vec<String> {
    HouseFrame::make(m, None).floor_notes().map(|n| n.text.clone()).collect()
}

/// Nothing in `m` overlaps and no end of a joist hangs in the air.
fn sound(name: &str, m: &ArchModel) {
    assert_eq!(overlaps(name, &members(m)), Vec::<String>::new());
    assert_eq!(loose(name, m), Vec::<String>::new());
}

fn count(m: &ArchModel, level: u32, role: MemberRole) -> usize {
    of(&floor(m, level), role).len()
}

fn longest(m: &ArchModel, level: u32) -> f64 {
    of(&floor(m, level), Joist).iter().map(|x| x.length).fold(0.0, f64::max)
}

fn set(m: &mut ArchModel, id: ArchId, framing: RoomFraming) {
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.framing = Some(Box::new(framing.clone())));
}

fn turned_to(degrees: f64) -> RoomFraming {
    RoomFraming { joist_direction: Some(degrees), ..Default::default() }
}

fn spaced(by: f64) -> RoomFraming {
    RoomFraming { joist_spacing: Some(by), ..Default::default() }
}

fn sized(name: &str) -> RoomFraming {
    RoomFraming { joist: LumberSize::named(name), ..Default::default() }
}

/// Two storeys with an outline like `corners` on a stem wall, no rooms.
fn stacked(corners: &[(f64, f64)]) -> ArchModel {
    let mut m = round(corners);
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    storey(&mut m, "Upper", 2.7, 0.3);
    m
}

/// Two storeys, 10 by 8 m, a wall under the middle of the upper floor and three rooms on it: two in front, one behind.
fn three_rooms() -> (ArchModel, [ArchId; 3]) {
    let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    inside(&mut m, (0.0, 4.0), (10.0, 4.0));
    m.rooms.clear();
    for (a, b) in [((0.0, 4.0), (10.0, 4.0)), ((6.0, 0.0), (6.0, 4.0))] {
        let id = inside(&mut m, a, b);
        m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.base_level = 1);
    }
    let left = room(&mut m, 1, &rect(0.1, 0.1, 5.95, 3.95));
    let right = room(&mut m, 1, &rect(6.05, 0.1, 9.9, 3.95));
    let back = room(&mut m, 1, &rect(0.1, 4.05, 9.9, 7.9));
    (m, [left, right, back])
}

#[test]
fn every_room_framed_like_another_one_has_its_joists() {
    let (m, ids) = three_rooms();
    sound("as the house", &m);
    for (name, own) in [("turned", turned_to(0.0)), ("closer", spaced(0.3)), ("2x8", sized("2x8"))] {
        for which in [&ids[..], &[ids[0], ids[2]], &[ids[0], ids[1]], &[ids[1], ids[2]]] {
            let mut m = m.clone();
            which.iter().for_each(|id| set(&mut m, *id, own.clone()));
            let frame = HouseFrame::make(&m, None);
            for id in which {
                let there = frame.joists_under(*id).unwrap_or_else(|| panic!("{name}: r{} has no joists", id.0));
                assert_eq!(there.direction, own.joist_direction.unwrap_or(90.0), "{name}");
                assert!(own.joist_spacing.is_none_or(|s| s == there.spacing) && own.joist.as_ref().is_none_or(|s| *s == there.size), "{name}");
                let shown = frame.floor_under(&m, m.room(*id).expect("a room"), |r| r.id == *id).expect("framed");
                assert!(of(&shown, Joist).len() > 5, "{name}");
            }
            assert!(ids.iter().all(|id| frame.joists_under(*id).is_some()), "{name}: the other rooms keep the frame of the floor");
            sound(name, &m);
        }
    }
}

/// The hole of a stair is framed the same whoever says how the joists of its room run.
#[test]
fn a_stair_in_a_room_framed_by_itself_has_its_headers() {
    let m = two_storeys();
    for own in [turned_to(0.0), spaced(0.3), sized("2x8")] {
        let mut m = m.clone();
        let id = m.rooms[1].id;
        set(&mut m, id, own);
        assert_eq!(count(&m, 1, Header), 4);
        assert!(count(&m, 1, Trimmer) >= 4);
        sound("own room", &m);
    }
}

/// A partition that ends in the room is no edge of its floor.
#[test]
fn joists_go_on_under_a_partition_that_ends_free() {
    let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    let stub = inside(&mut m, (4.0, 0.0), (4.0, 3.0));
    m.walls.iter_mut().filter(|w| w.id == stub).for_each(|w| w.base_level = 1);
    let upper = m.rooms[0].id;
    for half in [0.05, 0.049] {
        m.rooms[0].polygon =
            [(0.1, 0.1), (4.0 - half, 0.1), (4.0 - half, 3.0), (4.0 + half, 3.0), (4.0 + half, 0.1), (9.9, 0.1), (9.9, 7.9), (0.1, 7.9)]
                .map(|(x, y)| at(x, y))
                .to_vec();
        for own in [spaced(0.3), turned_to(0.0)] {
            let mut m = m.clone();
            set(&mut m, upper, own);
            assert_eq!((count(&m, 1, Header), count(&m, 1, Trimmer), count(&m, 1, Rim)), (0, 0, 4), "{half}");
            sound("a stub", &m);
        }
    }
}

/// Where a rim has nothing right under it, all along it.
fn hanging(name: &str, m: &ArchModel, level: u32) -> Vec<String> {
    let all = members(m);
    let mut out = Vec::new();
    for x in of(&floor(m, level), Rim) {
        let under = |p: Vec2| all.iter().any(|o| (z_of(o).1 - z_of(x).0).abs() < TOUCH && point_in_polygon(&o.board.ring, p));
        let odd = (1..20).filter(|k| !under(crate::frame::on_middle(&x.board.ring, f64::from(*k) / 20.0))).count();
        if odd > 0 {
            out.push(format!("{name}: {} hangs at {odd} of 19 places", x.key));
        }
    }
    out
}

#[test]
fn plates_lie_as_high_as_the_joists_of_the_room_over_them() {
    let on_stem = || {
        let mut m = cottage();
        m.rooms.clear();
        inside(&mut m, (4.0, 0.0), (4.0, 6.0));
        let ids = [room(&mut m, 0, &rect(0.1, 0.1, 3.95, 5.9)), room(&mut m, 0, &rect(4.05, 0.1, 7.9, 5.9))];
        (m, ids)
    };
    let on_concrete = || {
        let (mut m, ids) = on_stem();
        m.levels.push(Level { index: 1, name: "Basement".into(), elevation: -2.7, ..Default::default() });
        let down: Vec<Wall> = m.walls.iter().map(|w| Wall { base_level: 1, wall_type: CONCRETE_WALL_TYPE.into(), ..w.clone() }).collect();
        down.into_iter().for_each(|w| drop(m.push_wall(w)));
        (m, ids)
    };
    for (name, (m, ids)) in [("stem", on_stem()), ("concrete", on_concrete())] {
        for (house, own) in [("2x10", "2x8"), ("2x8", "2x10"), ("2x10", "2x6")] {
            let mut m = m.clone();
            m.frame = Some(FrameSettings { enabled: true, joist: LumberSize::named(house), ..Default::default() });
            set(&mut m, ids[1], sized(own));
            let name = format!("{name}, {own} in {house}");
            sound(&name, &m);
            assert_eq!(hanging(&name, &m, 0), Vec::<String>::new());
        }
    }
}

#[test]
fn a_wall_between_two_depths_of_joists_ends_under_the_deeper_ones() {
    let (m, ids) = three_rooms();
    for (house, own, who) in [("2x10", "2x6", 2), ("2x10", "2x6", 0), ("2x8", "2x10", 2), ("2x8", "2x10", 0)] {
        let mut m = m.clone();
        m.frame = Some(FrameSettings { enabled: true, joist: LumberSize::named(house), ..Default::default() });
        set(&mut m, ids[who], sized(own));
        sound(&format!("{own} in {house} under r{who}"), &m);
    }
}

/// `foundation` without a level makes one on every level with a wall that has none under it.
#[test]
fn a_foundation_that_does_not_reach_the_ground_holds_no_floor() {
    let out = |kind: Option<FoundationKind>| {
        let mut m = cottage();
        storey(&mut m, "Upper", 2.7, 0.3);
        for w in m.walls.iter_mut().filter(|w| w.base_level == 1) {
            (w.start.y, w.end.y) = (w.start.y - if w.start.y < 1.0 { 1.5 } else { 0.0 }, w.end.y - if w.end.y < 1.0 { 1.5 } else { 0.0 });
        }
        m.rooms[1].polygon.iter_mut().filter(|p| p.y < 1.0).for_each(|p| p.y -= 1.5);
        m.foundations.extend(kind.map(|kind| Foundation { id: ArchId(7), level: 1, kind, ..Default::default() }));
        m
    };
    let want = floor(&out(None), 1);
    assert_eq!(said(&out(None)), ["w4 stands 1.50 m out past the wall below. A beam is needed."]);
    for kind in [FoundationKind::Slab, FoundationKind::Stem] {
        let m = out(Some(kind));
        assert!(floor(&m, 1) == want && said(&m) == said(&out(None)), "{kind:?}: {:?}", said(&m));
    }
    // One made before the rooms stands under no wall at all.
    let mut m = cottage();
    storey(&mut m, "Upper", 2.7, 0.3);
    let want = floor(&m, 1);
    for kind in [FoundationKind::Slab, FoundationKind::Stem] {
        m.foundations.truncate(1);
        m.foundations.push(Foundation { id: ArchId(7), level: 1, kind, ..Default::default() });
        assert!(floor(&m, 1) == want && said(&m).is_empty(), "{kind:?}");
    }
    // On a level near the ground it does hold, under the walls that have none below them.
    let mut m = cottage();
    m.levels[0].elevation = 0.9;
    assert_eq!(count(&m, 0, SillPlate), 4);
    m.foundations[0].kind = FoundationKind::Slab;
    assert!(floor(&m, 0).is_empty());
    m.levels[0].elevation = 90.0;
    assert!(floor(&m, 0).is_empty(), "however high its zero is");
    // The ground beside the house as high as the upper floor.
    let mut m = out(Some(FoundationKind::Stem));
    let boundary = [(-50.0, -50.0), (50.0, -50.0), (50.0, 50.0), (-50.0, 50.0)].map(|(x, y)| at(x, y)).to_vec();
    m.terrain = Some(cadcraft_doc::arch::Terrain { boundary, default_elevation: 2.4, pad: false, ..Default::default() });
    assert!(count(&m, 1, SillPlate) > 0 && !said(&m).iter().any(|t| t.starts_with("w4")), "{:?}", said(&m));
}

/// A step in a front is an edge of the floor however short it is.
#[test]
fn a_small_step_in_a_front_has_square_rims() {
    for by in [0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4, 0.6, -0.1, -0.3, -0.6] {
        let mut m = stacked(&[(0.0, 0.0), (5.0, 0.0), (5.0, by), (10.0, by), (10.0, 8.0), (0.0, 8.0)]);
        inside(&mut m, (0.0, 4.0), (10.0, 4.0));
        let name = format!("{by}");
        for m in [m.clone(), turned(&m, 31.0)].into_iter().chain(every_way(&m).into_iter().take(2)) {
            assert_eq!(overlaps(&name, &members(&m)), Vec::<String>::new());
            // A rim runs on to the end of the corner, past the plates of the wall under it.
            let ends: Vec<String> = loose(&name, &m).into_iter().filter(|t| !t.contains("/rim@")).collect();
            assert!(ends.is_empty(), "{ends:?}");
            for level in [0, 1] {
                let list = floor_or_loose(&m, level);
                let ways: Vec<Vec2> = of(&list, Rim).iter().map(|x| x.board.along).collect();
                let square = |d: &Vec2| ways[0].dot(*d).abs() < 1e-6 || ways[0].cross(*d).abs() < 1e-6;
                assert!(ways.len() >= 5 && ways.iter().all(square), "{by}: {ways:?}");
            }
        }
    }
}

fn floor_or_loose(m: &ArchModel, level: u32) -> Vec<Member> {
    let frame = HouseFrame::make(m, None);
    floor(m, level).into_iter().chain(frame.loose_floor(level).into_iter().flat_map(|f| f.iter().cloned())).collect()
}

/// An outside wall from `a` through `mid` to `b`.
fn arc(m: &mut ArchModel, level: u32, (a, mid, b): (Vec2, Vec2, Vec2)) {
    let curve = OvalArc::through(a, mid, b).and_then(|c| c.to_curve());
    let w = Wall { height: 2.7, base_level: level, curve, ..Wall::new(a, b, 0.2) };
    assert!(w.is_curved(), "a curved wall");
    m.push_wall(w);
}

/// A curved wall stands without studs, and the floor goes out to it all the same.
#[test]
fn a_floor_follows_a_curved_wall() {
    let half_round = |m: &mut ArchModel, level| {
        for (a, b) in [((8.0, 8.0), (0.0, 8.0)), ((0.0, 8.0), (0.0, 0.0)), ((0.0, 0.0), (8.0, 0.0))] {
            m.push_wall(Wall { height: 2.7, base_level: level, ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2) });
        }
        arc(m, level, (at(8.0, 0.0), at(12.0, 4.0), at(8.0, 8.0)));
    };
    let bow = |m: &mut ArchModel, level| {
        for (a, b) in
            [((6.0, 0.0), (10.0, 0.0)), ((10.0, 0.0), (10.0, 8.0)), ((10.0, 8.0), (0.0, 8.0)), ((0.0, 8.0), (0.0, 0.0)), ((0.0, 0.0), (3.0, 0.0))]
        {
            m.push_wall(Wall { height: 2.7, base_level: level, ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2) });
        }
        arc(m, level, (at(3.0, 0.0), at(4.5, -0.8), at(6.0, 0.0)));
    };
    type Walls<'a> = &'a dyn Fn(&mut ArchModel, u32);
    for (name, walls, out) in [("half round", &half_round as Walls, at(11.0, 4.0)), ("bow", &bow as Walls, at(4.5, -0.4))] {
        let mut m = round(&[]);
        m.levels =
            vec![Level { name: "Main".into(), ..Default::default() }, Level { index: 1, name: "Upper".into(), elevation: 2.7, ..Default::default() }];
        stem(&mut m, 0);
        walls(&mut m, 0);
        walls(&mut m, 1);
        for level in [0, 1] {
            let list = floor_or_loose(&m, level);
            let square = |x: &&Member| x.board.along == Vec2::X || x.board.along.dot(Vec2::X).abs() < 1e-9;
            assert!(of(&list, Joist).len() > 15 && of(&list, Joist).iter().all(square), "{name}: {} {:?}", list.len(), said(&m));
            // Some joist lies out in the round part.
            let near = |x: &Member| (0..=40).any(|k| crate::frame::on_middle(&x.board.ring, f64::from(k) / 40.0).dist(out) < 0.45);
            assert!(of(&list, Joist).iter().any(|x| near(x)), "{name} {level}");
        }
        assert_eq!(overlaps(name, &members(&m)), Vec::<String>::new());
        // The wall under the upper floor ends at its joists.
        let curved = m.walls.iter().find(|w| w.is_curved() && w.base_level == 0).expect("a curved wall").id;
        let frame = HouseFrame::make(&m, None);
        assert_eq!(frame.cut(curved).map(|c| (c.top * 1e3).round()), Some(2447.0), "{name}");
    }
}

#[test]
fn a_girder_under_the_lowest_floor_carries_its_joists() {
    let mut m = round(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    room(&mut m, 0, &rect(0.1, 0.1, 9.9, 7.9));
    assert!(longest(&m, 0) > 7.9);
    for (top, plates) in [(-0.253, 4), (-0.291, 5)] {
        let mut m = m.clone();
        m.push_beam(Beam { start: at(0.1, 4.0), end: at(9.9, 4.0), bottom: Some(top - 0.24), ..Default::default() });
        assert!(longest(&m, 0) < 4.2, "{top}: {}", longest(&m, 0));
        assert_eq!(count(&m, 0, SillPlate), plates, "{top}");
        assert!(count(&m, 0, Blocking) > 15);
        sound("girder", &m);
    }
    // One over the floor is no support for it.
    m.push_beam(Beam { start: at(0.1, 4.0), end: at(9.9, 4.0), bottom: Some(2.1), ..Default::default() });
    assert!(longest(&m, 0) > 7.9 && said(&m).len() == 1, "{:?}", said(&m));
}

/// Joists longer than any board with nothing under them are named, by the level or by the room of their own.
#[test]
fn joists_that_run_far_with_nothing_under_them_are_named() {
    let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    let far = |level: &str, by: &str| format!("The joists under {level} run {by} m with nothing under them.");
    assert_eq!(said(&m), [far("Main", "8.0"), far("Upper", "8.0")]);
    inside(&mut m, (0.0, 4.0), (5.0, 4.0));
    assert_eq!(said(&m), [far("Main", "8.0"), far("Upper", "8.0")]);
    m.walls.last_mut().expect("the wall").end.x = 10.0;
    assert_eq!(said(&m), [far("Main", "8.0")]);
    let (mut m, ids) = three_rooms();
    set(&mut m, ids[2], turned_to(0.0));
    assert_eq!(said(&m), [far("Main", "8.0"), far(&cadcraft_doc::arch::room_label(ids[2]), "10.0")]);
}

#[test]
fn plates_on_beams_and_on_concrete_end_at_the_plates_they_meet() {
    let basement = |wall_type: &str| {
        let mut m = round(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
        m.levels = vec![
            Level { name: "Main".into(), ..Default::default() },
            Level { index: 1, name: "Basement".into(), elevation: -2.7, ..Default::default() },
        ];
        let down: Vec<Wall> = m.walls.iter().map(|w| Wall { base_level: 1, wall_type: wall_type.into(), ..w.clone() }).collect();
        down.into_iter().for_each(|w| drop(m.push_wall(w)));
        room(&mut m, 0, &rect(0.1, 0.1, 9.9, 7.9));
        m
    };
    for wall_type in [CONCRETE_WALL_TYPE, ""] {
        for (from, to) in [(0.0, 10.0), (0.1, 9.9), (-0.1, 10.1)] {
            for under in [0.038, 0.06] {
                let mut m = basement(wall_type);
                m.push_beam(Beam { level: 1, start: at(from, 4.0), end: at(to, 4.0), bottom: Some(2.447 - under - 0.24), ..Default::default() });
                // A wall across it that carries nothing has plates too.
                let id = inside(&mut m, (3.0, 0.0), (3.0, 3.93));
                m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.base_level = 1);
                let all = members(&m);
                let on_beam = |x: &&Member| x.board.along.x.abs() > 0.9 && (crate::poly::centre(&x.board.ring).y - 4.0).abs() < 0.01;
                let plate = of(&all, SillPlate).into_iter().find(on_beam).expect("a plate on the beam");
                assert!(plate.length > 9.0, "{}", plate.length);
                assert_eq!(overlaps("beam", &all), Vec::<String>::new(), "{wall_type} {from} {under}");
            }
        }
    }
    // Walls of concrete that end at framed ones, under one floor.
    let mut m = round(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    for (a, b) in [((10.0, 1.0), (16.0, 1.0)), ((16.0, 1.0), (16.0, 7.0)), ((16.0, 7.0), (10.0, 7.0))] {
        m.push_wall(Wall { height: 2.7, wall_type: CONCRETE_WALL_TYPE.into(), ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2) });
    }
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    m.levels.push(Level { index: 1, name: "Upper".into(), elevation: 2.7, ..Default::default() });
    let ring = [(0.0, 0.0), (10.0, 0.0), (10.0, 1.0), (16.0, 1.0), (16.0, 7.0), (10.0, 7.0), (10.0, 8.0), (0.0, 8.0)];
    for (k, a) in ring.iter().enumerate() {
        let b = ring[(k + 1) % ring.len()];
        m.push_wall(Wall { height: 2.4, base_level: 1, ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2) });
    }
    assert_eq!(overlaps("garage", &members(&m)), Vec::<String>::new());
}

/// Blocking stands between joists that go over the wall under it, not along one they end at.
#[test]
fn blocking_stands_only_where_joists_cross_a_wall() {
    let corners = [(0.0, 0.0), (12.0, 0.0), (12.0, 5.0), (6.0, 5.0), (6.0, 10.0), (0.0, 10.0)];
    for middle in [false, true] {
        let mut m = stacked(&corners);
        if middle {
            inside(&mut m, (0.0, 5.0), (6.0, 5.0));
        }
        let out = of(&floor(&m, 1), Blocking).iter().filter(|x| crate::poly::centre(&x.board.ring).x > 6.3).count();
        assert_eq!(out, 0, "{middle}");
        assert!(!middle || count(&m, 1, Blocking) > 10);
    }
}

/// Every piece of a joist cut over a wall lies on that wall, also at its free end.
#[test]
fn a_joist_is_cut_only_where_both_pieces_lie_on_the_wall() {
    let walls = (0..24).map(|k| (0.0, 4.0 + 0.02 * f64::from(k))).chain((0..12).map(|k| (3.8 + 0.04 * f64::from(k), 6.0)));
    for (from, to) in walls {
        let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
        inside(&mut m, (from, 4.0), (to, 4.0));
        sound(&format!("{from} to {to}"), &m);
        assert!(count(&m, 1, Joist) > 26, "{from} to {to}: some are cut");
    }
}

/// A straight flight at a slant: the hole is framed square to the joists, its own edges between those boards.
#[test]
fn a_stair_at_a_slant_is_framed_square_to_the_joists() {
    for slant in [30.0, 45.0, -20.0] {
        let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
        let way = Vec2::from_angle(f64::to_radians(slant));
        let from = if slant < 0.0 { at(2.5, 3.4) } else { at(2.5, 1.0) };
        let well = [at(0.0, -0.5), at(3.2, -0.5), at(3.2, 0.5), at(0.0, 0.5)].map(|p| from + way * p.x + way.perp() * p.y).to_vec();
        m.stairs.push(Stair { well: well.clone(), from_level: 0, to_level: 1, ..Default::default() });
        let list = floor(&m, 1);
        let square = |x: &&&Member| x.board.along.x.abs() < 1e-6 || x.board.along.y.abs() < 1e-6;
        let headers = of(&list, Header);
        assert!(headers.iter().filter(square).count() >= 4 && headers.iter().filter(|x| !square(x)).count() == 8, "{slant}: {}", headers.len());
        // The double joists beside the hole run past it to what carries the floor.
        let trimmers = of(&list, Trimmer);
        assert!(trimmers.len() >= 4 && trimmers.iter().map(|x| x.length).fold(0.0, f64::max) > 7.0, "{slant}");
        for x in &list {
            assert!(!point_in_polygon(&well, crate::poly::centre(&x.board.ring)), "{slant}: {} lies in the hole", x.key);
            assert!(depth(&x.board.ring, &well) <= 1e-3, "{slant}: {} stands in the hole", x.key);
        }
        sound("slant", &m);
    }
    // The joists at a slant to a square hole, by the room it is cut out of.
    let mut m = two_storeys();
    let id = m.rooms[1].id;
    set(&mut m, id, turned_to(30.0));
    let list = floor(&m, 1);
    let square = |x: &&&Member| (x.board.along.dot(Vec2::from_angle(f64::to_radians(30.0))).abs() * 2.0 - 1.0).abs() > 1.0 - 1e-6;
    assert!(of(&list, Header).iter().filter(square).count() >= 2 && of(&list, Header).iter().filter(|x| !square(x)).count() >= 4);
    assert_eq!(overlaps("turned room", &members(&m)), Vec::<String>::new());
    // A round hole is boxed.
    let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    let well: Vec<Vec2> = (0..24).map(|k| at(4.0, 3.0) + Vec2::from_angle(f64::from(k) * std::f64::consts::TAU / 24.0) * 0.9).collect();
    m.stairs.push(Stair { well, from_level: 0, to_level: 1, ..Default::default() });
    assert_eq!(count(&m, 1, Header), 4);
    sound("round", &m);
}

/// An L-shaped plan with a stair past the inner corner: the header there is cut to the room it has.
#[test]
fn a_header_goes_as_far_as_it_has_room() {
    let mut m = stacked(&[(0.0, 0.0), (7.0, 0.0), (7.0, 4.0), (4.5, 4.0), (4.5, 12.0), (0.0, 12.0)]);
    m.stairs.push(Stair { well: rect(3.5, 2.0, 4.5, 6.0).map(|(x, y)| at(x, y)).to_vec(), from_level: 0, to_level: 1, ..Default::default() });
    assert_eq!(loose("L", &m), Vec::<String>::new());
    assert_eq!(overlaps("L", &members(&m)), Vec::<String>::new());
}

#[test]
fn a_window_into_the_joists_is_named_where_the_floor_covers_a_part_of_its_wall() {
    let mut m = cottage();
    storey(&mut m, "Upper", 2.7, 0.3);
    for w in m.walls.iter_mut().filter(|w| w.base_level == 1) {
        (w.start.x, w.end.x) = (w.start.x.min(5.0), w.end.x.min(5.0));
    }
    m.rooms[1].polygon.iter_mut().for_each(|p| p.x = p.x.min(4.9));
    m.walls[0].cast = Some(Default::default());
    m.walls[0].height = 3.0;
    for (offset, high) in [(2.0, true), (7.0, false)] {
        let mut m = m.clone();
        m.push_opening(Opening { height: 1.65, ..window(0, offset, 1.0) });
        let frame = HouseFrame::make(&m, None);
        assert_eq!(frame.notes().any(|n| n.opening.is_some() && n.text.contains("into the joists")), high, "{offset}");
    }
}

#[test]
fn how_far_a_wall_stands_in_is_measured_between_the_faces() {
    for (by, said_as) in [(1.0, "0.80"), (0.7, "0.50")] {
        let mut m = cottage();
        storey(&mut m, "Upper", 2.7, 0.3);
        for w in m.walls.iter_mut().filter(|w| w.base_level == 1) {
            (w.start.y, w.end.y) = (w.start.y.max(by), w.end.y.max(by));
        }
        m.rooms[1].polygon.iter_mut().for_each(|p| p.y = p.y.max(by + 0.1));
        assert_eq!(said(&m), [format!("w4 stands {said_as} m inside the wall below. A beam is needed.")]);
    }
}

/// The floor of a room without walls on a level without any.
#[test]
fn a_floor_that_ends_past_its_support_is_named_without_a_wall_on_it() {
    let mut m = cottage();
    inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    m.levels.push(Level { index: 1, name: "Attic".into(), elevation: 2.7, ..Default::default() });
    let id = room(&mut m, 1, &rect(1.0, 1.0, 7.0, 5.0));
    let label = cadcraft_doc::arch::room_label(id);
    assert_eq!(said(&m), [format!("The floor of {label} ends 1.95 m past what is under it. A beam is needed.")]);
    // Out to the outside walls it rests on them.
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.polygon = rect(-0.1, -0.1, 8.1, 6.1).map(|(x, y)| at(x, y)).to_vec());
    assert!(said(&m).is_empty(), "{:?}", said(&m));
}

/// A wing with joists of its own beside an inner corner, and a room round the corner.
#[test]
fn a_wing_framed_by_itself_meets_the_rest_at_the_inner_corner() {
    let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (5.0, 4.0), (5.0, 9.0), (0.0, 9.0)];
    // Over walls 0.3 thick the edge of the floor is 3 mm off the middle of the wall between the rooms.
    for (y, below) in [(4.0, 0.2), (4.0, 0.3), (4.0, 0.25), (3.6, 0.2), (3.93, 0.2), (4.3, 0.2)] {
        let mut m = stacked(&corners);
        m.walls.iter_mut().filter(|w| w.base_level == 0).for_each(|w| w.thickness = below);
        m.rooms.clear();
        inside(&mut m, (0.0, y), (5.0, y));
        let id = inside(&mut m, (0.0, y), (5.0, y));
        m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.base_level = 1);
        let front = if y > 4.0 { 3.9 } else { y - 0.05 };
        let body = room(&mut m, 1, &[(0.1, 0.1), (9.9, 0.1), (9.9, 3.9), (4.9, 3.9), (4.9, front.max(y - 0.05)), (0.1, front.max(y - 0.05))]);
        let wing = room(&mut m, 1, &rect(0.1, y + 0.05, 4.9, 8.9));
        for (who, own) in [(wing, spaced(0.3)), (body, spaced(0.3)), (wing, turned_to(90.0)), (wing, turned_to(0.0)), (body, turned_to(0.0))] {
            let mut m = m.clone();
            set(&mut m, who, own.clone());
            sound(&format!("{y} {below} r{} {own:?}", who.0), &m);
        }
    }
}

/// All rooms but one turned, in the middle of a floor with no wall under its corner: the double boards round the one
/// that is left meet there in the air, and that is said.
#[test]
fn a_corner_of_double_boards_with_nothing_under_it_is_named() {
    let (m, ids) = three_rooms();
    let corner = |m: &ArchModel| said(m).into_iter().filter(|t| t.contains("post")).collect::<Vec<_>>();
    let mut on_wall = m.clone();
    [ids[0], ids[2]].iter().for_each(|id| set(&mut on_wall, *id, turned_to(0.0)));
    assert!(corner(&on_wall).is_empty(), "the wall under the corner holds it");
    // Also where the boards stand past the middle of the wall, between two rooms with framing of their own.
    let mut past = m.clone();
    set(&mut past, ids[0], spaced(0.3));
    set(&mut past, ids[2], RoomFraming { joist_spacing: Some(0.3), ..turned_to(0.0) });
    assert!(corner(&past).is_empty(), "{:?}", corner(&past));
    let mut m = on_wall;
    m.walls.retain(|w| w.exterior || w.base_level == 1);
    let label = cadcraft_doc::arch::room_label(ids[1]);
    assert_eq!(corner(&m), [format!("The double joists round {label} meet at a corner with nothing under it. A post is needed.")]);
}

/// Two rooms beside each other, each framed in its own way: double boards between them.
#[test]
fn two_rooms_framed_in_two_ways_have_double_boards_between_them() {
    let (mut m, ids) = three_rooms();
    // A partition that ends free in the room behind.
    m.rooms[2].polygon =
        [(0.1, 4.05), (4.0, 4.05), (4.0, 6.0), (4.1, 6.0), (4.1, 4.05), (9.9, 4.05), (9.9, 7.9), (0.1, 7.9)].map(|(x, y)| at(x, y)).to_vec();
    let stub = inside(&mut m, (4.05, 4.0), (4.05, 6.0));
    m.walls.iter_mut().filter(|w| w.id == stub).for_each(|w| w.base_level = 1);
    for (one, other) in [(30.0, 0.0), (0.0, 30.0), (45.0, 100.0)] {
        let mut m = m.clone();
        set(&mut m, ids[2], turned_to(one));
        set(&mut m, ids[0], turned_to(other));
        let list = floor(&m, 1);
        let between = |x: &&Member| {
            matches!(x.key.role, Header | Trimmer) && x.board.along.y.abs() < 1e-6 && (crate::poly::centre(&x.board.ring).y - 4.0).abs() < 0.1
        };
        let long: f64 = list.iter().filter(between).map(|x| x.length).sum();
        assert!(long > 18.0, "{one} {other}: {long}");
        assert_eq!(overlaps("two ways", &members(&m)), Vec::<String>::new());
    }
}
