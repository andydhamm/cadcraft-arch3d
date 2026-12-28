//! No wood lies in the floor of a garage, and the floor of the house ends properly beside it.

use cadcraft_doc::arch::OpeningKind;

use super::cases::{members, said, set, sound, turned_to};
use super::*;
use crate::drawn::every_way;
use crate::frame::{Concrete, ConcretePart};

const GARAGE: RoomType = RoomType::Garage;

fn garage_door(m: &mut ArchModel, wall: usize, offset: f64) {
    let host = m.walls[wall].id;
    m.push_opening(Opening { host, offset, width: 2.6, height: 2.1, kind: OpeningKind::GarageDoor, ..Default::default() });
}

fn make_garage(m: &mut ArchModel, id: ArchId) {
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.room_type = GARAGE);
}

/// A house 12 by 7 m on a stem wall whose right 5 m are a garage behind an inside wall.
fn in_line() -> (ArchModel, ArchId) {
    let mut m = round(&[(0.0, 0.0), (12.0, 0.0), (12.0, 7.0), (0.0, 7.0)]);
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    inside(&mut m, (7.0, 0.0), (7.0, 7.0));
    room(&mut m, 0, &rect(0.1, 0.1, 6.95, 6.9));
    let id = room(&mut m, 0, &rect(7.05, 0.1, 11.9, 6.9));
    make_garage(&mut m, id);
    garage_door(&mut m, 0, 9.5);
    (m, id)
}

/// A house 8 by 6 m with a garage of three outside walls against its right side, `front` m in front of its front.
fn added(front: f64) -> (ArchModel, ArchId) {
    let mut m = cottage();
    for (a, b) in [((8.0, -front), (12.0, -front)), ((12.0, -front), (12.0, 5.0)), ((12.0, 5.0), (8.0, 5.0))] {
        m.push_wall(Wall { height: 2.7, ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2) });
    }
    if front > 0.0 {
        m.push_wall(Wall { height: 2.7, ..Wall::new(at(8.0, 0.0), at(8.0, -front), 0.2) });
    }
    let id = room(&mut m, 0, &rect(8.1, 0.1 - front, 11.9, 4.9));
    make_garage(&mut m, id);
    garage_door(&mut m, 4, 2.0);
    (m, id)
}

/// A house whose garage has a level of its own, `down` lower, on the other side of its right wall.
fn on_a_lower_level(down: f64) -> (ArchModel, ArchId) {
    let mut m = cottage();
    m.levels.push(Level { index: 1, name: "Garage".into(), elevation: -down, ..Default::default() });
    for (a, b) in [((8.0, 0.0), (12.0, 0.0)), ((12.0, 0.0), (12.0, 5.0)), ((12.0, 5.0), (8.0, 5.0))] {
        m.push_wall(Wall { height: 2.7 + down, base_level: 1, ..Wall::new(at(a.0, a.1), at(b.0, b.1), 0.2) });
    }
    stem(&mut m, 1);
    let id = room(&mut m, 1, &rect(8.1, 0.1, 11.9, 4.9));
    make_garage(&mut m, id);
    garage_door(&mut m, 4, 2.0);
    (m, id)
}

fn with_a_storey(mut m: ArchModel) -> ArchModel {
    storey(&mut m, "Upper", 2.7, 0.3);
    m
}

/// Every house with a garage in it, and the garage.
fn garages() -> Vec<(String, ArchModel, ArchId)> {
    let mut out: Vec<(String, ArchModel, ArchId)> = Vec::new();
    let mut put = |name: &str, (m, id): (ArchModel, ArchId)| {
        out.push((name.into(), m.clone(), id));
        out.push((format!("{name}, turned"), turned(&m, 17.0), id));
        let metric = FrameSettings { enabled: true, standard: LumberStandard::Metric, ..Default::default() };
        out.push((format!("{name}, metric"), ArchModel { frame: Some(metric), ..m }, id));
    };
    put("in line", in_line());
    put("added", added(0.0));
    put("in front", added(1.5));
    put("lower", on_a_lower_level(0.15));
    let (m, id) = in_line();
    put("under a storey", (with_a_storey(m), id));
    let (mut m, id) = in_line();
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.floor_height = Some(-0.15));
    put("a step down", (m, id));
    let (mut m, id) = in_line();
    m.foundations.clear();
    put("no foundation", (m, id));
    let (mut m, id) = in_line();
    m.walls.iter_mut().filter(|w| w.exterior).for_each(|w| w.thickness = 0.3);
    m.rooms.iter_mut().for_each(|r| r.polygon.iter_mut().for_each(|p| *p = at(if p.x < 0.5 { 0.15 } else { p.x.min(11.85) }, p.y.clamp(0.15, 6.85))));
    put("thick walls", (m, id));
    out
}

/// The boards of the floors that lie in the garage `id`.
fn in_the_garage(m: &ArchModel, id: ArchId) -> Vec<String> {
    let garage = m.room(id).expect("a garage");
    let list = floor(m, garage.level);
    list.iter().filter(|x| depth(&x.board.ring, &garage.polygon) > 1e-3).map(|x| x.key.to_string()).collect()
}

fn concrete(m: &ArchModel, part: ConcretePart) -> Vec<Concrete> {
    HouseFrame::make(m, None).concrete().filter(|(_, c)| c.part == part).map(|(_, c)| c.clone()).collect()
}

#[test]
fn a_garage_has_no_wood_in_its_floor_and_the_house_beside_it_a_whole_one() {
    for (name, m, id) in garages() {
        let frame = HouseFrame::make(&m, None);
        assert_eq!(in_the_garage(&m, id), Vec::<String>::new(), "{name}");
        assert!(frame.floor(id).is_none() && frame.joists_under(id).is_none(), "{name}");
        // Beside it the floor has its joists, and a rim or a header on every side.
        let house = floor(&m, 0);
        assert!(of(&house, Joist).len() > 12 && of(&house, Rim).len() >= 4, "{name}: {}", of(&house, Rim).len());
        assert_eq!(overlaps(&name, &members(&m)), Vec::<String>::new());
        // Without a foundation the rims meet at a corner over nothing.
        assert!(name.starts_with("no foundation") || loose(&name, &m).is_empty(), "{:?}", loose(&name, &m));
        assert!(!said(&m).iter().any(|t| t.contains("hangs in it") || t.contains("beam is needed")), "{name}: {:?}", said(&m));
    }
}

/// The house's floor goes on under the wall between the two, up to the outer side of its studs, on a plate on a stem wall.
#[test]
fn the_floor_ends_under_the_wall_beside_the_garage_on_a_stem_wall() {
    let (m, _) = in_line();
    let list = floor(&m, 0);
    let side = |role| {
        of(&list, role)
            .into_iter()
            .filter(|x| x.board.along.x.abs() < 0.5)
            .max_by(|a, b| crate::poly::centre(&a.board.ring).x.total_cmp(&crate::poly::centre(&b.board.ring).x))
    };
    let x_of = |x: &Member| crate::panelling::extent(&x.board.ring, Vec2::X);
    let (rim, sill) = (side(Rim).expect("a rim"), side(SillPlate).expect("a sill"));
    // The studs of the wall are 89 mm in the middle of 100.
    assert!((x_of(rim).1 - 7.0445).abs() < 1e-6, "{:?}", x_of(rim));
    let stems = concrete(&m, ConcretePart::Stem);
    assert_eq!((stems.len(), concrete(&m, ConcretePart::Footing).len()), (1, 1));
    let stem = &stems[0];
    let on = crate::panelling::extent(&stem.ring, Vec2::X);
    assert!((on.1 - 7.05).abs() < 1e-9 && (on.0 - 6.85).abs() < 1e-9 && (stem.z.1 + 0.3).abs() < 1e-9, "{stem:?}");
    assert!(x_of(sill).0 >= on.0 - 1e-9 && x_of(sill).1 <= on.1 + 1e-9 && (z_of(sill).0 - stem.z.1).abs() < 0.0381);
    // Where the wall is an outside one the foundation has a stem wall already.
    assert!(concrete(&added(0.0).0, ConcretePart::Stem).is_empty() && concrete(&on_a_lower_level(0.15).0, ConcretePart::Stem).is_empty());
    // Without a foundation there is none.
    let (mut m, _) = in_line();
    m.foundations.clear();
    assert!(concrete(&m, ConcretePart::Stem).is_empty());
}

/// The concrete goes out under the plates of the outside walls round it, and lower under a door that stands lower.
#[test]
fn the_walls_round_a_garage_stand_on_its_concrete() {
    for (name, m, id) in garages() {
        let level = m.room(id).expect("a garage").level;
        let foot = m.level(level).expect("a level").elevation;
        let edges = concrete(&m, ConcretePart::Edge);
        assert!(edges.len() >= 3 && edges.iter().all(|c| c.of == id), "{name}: {}", edges.len());
        let wood = floor(&m, level);
        let frame = HouseFrame::make(&m, None);
        for w in m.walls.iter().filter(|w| w.base_level == level) {
            for x in of(frame.wall(w.id).expect("framed"), Plate).iter().filter(|x| (z_of(x).0 - foot).abs() < 1e-6) {
                for k in 1..40 {
                    let p = crate::frame::on_middle(&x.board.ring, f64::from(k) / 40.0);
                    // In the corner of a house that stands higher.
                    let of_house = |o: &&Wall| {
                        o.base_level != level && o.exterior && crate::poly::point_segment_dist(p, o.start, o.end) < o.thickness / 2.0 + 1e-6
                    };
                    if m.walls.iter().any(|o| of_house(&o)) {
                        continue;
                    }
                    let on_concrete = edges.iter().any(|c| (c.z.1 - foot).abs() < 1e-6 && point_in_polygon(&c.ring, p));
                    let on_wood = wood.iter().any(|j| {
                        z_of(j).1 > foot - 0.05
                            && crate::poly::point_segment_dist(
                                p,
                                crate::frame::on_middle(&j.board.ring, 0.0),
                                crate::frame::on_middle(&j.board.ring, 1.0),
                            ) < 0.25
                    });
                    assert!(on_concrete || on_wood, "{name}: w{} at {p:?} stands on nothing", w.id.0);
                }
            }
        }
        for (i, a) in edges.iter().enumerate() {
            assert!(edges[i + 1..].iter().all(|b| depth(&a.ring, &b.ring) < 1e-6), "{name}");
            assert!(wood.iter().all(|x| depth(&a.ring, &x.board.ring) < 1e-3 || z_of(x).0 >= a.z.1), "{name}");
        }
    }
    let (mut m, id) = in_line();
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.floor_height = Some(-0.15));
    let under_the_door: Vec<Concrete> = concrete(&m, ConcretePart::Edge).into_iter().filter(|c| point_in_polygon(&c.ring, at(9.5, 0.0))).collect();
    assert!(under_the_door.len() == 1 && (under_the_door[0].z.1 + 0.15).abs() < 1e-9, "{under_the_door:?}");
}

/// The floor of a storey over a garage is that storey's: it keeps its joists, and the garage's walls carry them.
#[test]
fn the_storey_over_a_garage_keeps_its_joists() {
    let (plain, id) = in_line();
    let m = with_a_storey(plain);
    let up = floor(&m, 1);
    let over = of(&up, Joist).into_iter().filter(|x| depth(&x.board.ring, &m.room(id).expect("a garage").polygon) > 0.0).count();
    assert!(over > 8, "{over}");
    let frame = HouseFrame::make(&m, None);
    let top = |w: usize| frame.wall(m.walls[w].id).expect("framed").iter().map(|x| z_of(x).1).fold(0.0, f64::max);
    assert!((0..5).all(|w| (top(w) - 2.447).abs() < 1e-9));
}

/// A garage nobody gave a type is one by its door, and says so; by its walls alone where it is no room.
#[test]
fn a_garage_door_makes_a_garage_of_a_room_without_a_type() {
    let (mut m, id) = in_line();
    let of_type = floor(&m, 0).len();
    let retype = |m: &mut ArchModel, t: RoomType| m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.room_type = t);
    assert!(!said(&m).iter().any(|t| t.contains("garage")));
    retype(&mut m, RoomType::Other);
    assert_eq!((in_the_garage(&m, id).len(), floor(&m, 0).len()), (0, of_type));
    assert!(said(&m).iter().any(|t| t == "A garage door opens into r1: it counts as a garage, and no joists lie in its floor."), "{:?}", said(&m));
    // Given another type on purpose it is a room like the others.
    retype(&mut m, RoomType::Utility);
    assert!(in_the_garage(&m, id).len() > 8 && !said(&m).iter().any(|t| t.contains("garage")));
    // No rooms at all.
    let garage = m.room(id).expect("a room").polygon.clone();
    m.rooms.clear();
    let frame = HouseFrame::make(&m, None);
    let list = frame.loose_floor(0).expect("the house has a floor");
    assert!(of(list, Joist).len() > 12 && list.iter().all(|x| depth(&x.board.ring, &garage) < 1e-3));
    assert!(said(&m).iter().any(|t| t.contains("part of Main without a room")), "{:?}", said(&m));
    m.openings.clear();
    assert!(HouseFrame::make(&m, None).loose_floor(0).expect("a floor").iter().any(|x| depth(&x.board.ring, &garage) > 0.01));
}

#[test]
fn settings_of_a_garage_change_nothing_and_its_walls_can_be_drawn_either_way() {
    let (m, id) = in_line();
    let list = |m: &ArchModel| {
        let mut all: Vec<String> = members(m)
            .iter()
            .filter(|x| x.key.host.framed != crate::frame::Framed::Wall)
            .map(|x| format!("{:?} {:.4?}", x.key.role, crate::poly::centre(&x.board.ring)))
            .collect();
        all.sort();
        all
    };
    let mut own = m.clone();
    set(&mut own, id, turned_to(0.0));
    assert_eq!(list(&own), list(&m));
    for other in every_way(&m) {
        assert_eq!(list(&other), list(&m));
    }
    // A house that is all garage has no floor frame at all.
    let mut all = cottage();
    all.rooms.iter_mut().for_each(|r| r.room_type = GARAGE);
    let frame = HouseFrame::make(&all, None);
    assert!(frame.joists(0).is_none() && floors(&all).is_empty() && frame.concrete().count() >= 4);
    sound("all garage", &all);
}

/// A house 5.1 m wide with a garage beside it that stands out 1.2 m: the outside wall there is thicker than the wall
/// between the two, and the corner of its room has a step.
fn standing_out(thick: f64) -> (ArchModel, ArchId) {
    let mut m = round(&[(0.0, 0.0), (5.1, 0.0), (5.1, -1.2), (10.8, -1.2), (10.8, 7.0), (0.0, 7.0)]);
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    let id = inside(&mut m, (5.1, 0.0), (5.1, 7.0));
    m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.thickness = thick);
    let h = thick / 2.0;
    room(&mut m, 0, &rect(0.1, 0.1, 5.1 - h, 6.9));
    let ring = [(5.2, -1.1), (10.7, -1.1), (10.7, 6.9), (5.1 + h, 6.9), (5.1 + h, 0.1), (5.2, 0.1)];
    let id = m.push_room(Room { polygon: ring.map(|(x, y)| at(x, y)).to_vec(), room_type: GARAGE, ..Default::default() });
    (m, id)
}

#[test]
fn the_floor_beside_a_garage_has_no_step_where_the_outside_wall_is_thicker() {
    for thick in [0.1, 0.12, 0.15, 0.18] {
        let (m, id) = standing_out(thick);
        for (name, m) in [("standing out", m.clone()), ("turned", turned(&m, 30.0))] {
            let name = format!("{name} {thick}");
            assert_eq!(in_the_garage(&m, id), Vec::<String>::new(), "{name}");
            assert_eq!(overlaps(&name, &members(&m)), Vec::<String>::new());
            assert_eq!(of(&floor(&m, 0), Rim).len(), 4, "{name}");
        }
    }
}

/// Under the wall between two garages lies concrete, once, and no strip of a wooden floor.
#[test]
fn two_garages_side_by_side_have_concrete_under_the_wall_between_them() {
    let (mut m, first) = in_line();
    m.rooms.retain(|r| r.id == first);
    let wall = inside(&mut m, (9.6, 0.0), (9.6, 7.0));
    m.rooms.iter_mut().for_each(|r| r.polygon = rect(7.05, 0.1, 9.55, 6.9).map(|(x, y)| at(x, y)).to_vec());
    let second = room(&mut m, 0, &rect(9.65, 0.1, 11.9, 6.9));
    make_garage(&mut m, second);
    for (name, m) in [("side by side", m.clone()), ("turned", turned(&m, 30.0))] {
        for id in [first, second] {
            assert_eq!(in_the_garage(&m, id), Vec::<String>::new(), "{name}");
        }
        assert_eq!(overlaps(name, &members(&m)), Vec::<String>::new());
        let w = m.wall(wall).expect("a wall");
        assert!(!floor(&m, 0).iter().any(|x| point_in_polygon(&x.board.ring, w.start.mid(w.end))));
        let edges = concrete(&m, ConcretePart::Edge);
        for k in 0..=20 {
            let p = w.start.lerp(w.end, f64::from(k) / 20.0);
            assert_eq!(edges.iter().filter(|c| point_in_polygon(&c.ring, p)).count(), 1, "{name}: {k}");
        }
        assert!(edges.iter().enumerate().all(|(i, a)| edges[i + 1..].iter().all(|b| depth(&a.ring, &b.ring) < 1e-6)), "{name}");
    }
    // All of the house garages: no floor is left between them.
    let mut m = m;
    let third = room(&mut m, 0, &rect(0.1, 0.1, 6.95, 6.9));
    make_garage(&mut m, third);
    assert!(floors(&m).is_empty(), "{:?}", floors(&m).iter().map(|x| x.key.to_string()).collect::<Vec<_>>());
}

/// A wall that ends free in the garage stands on its concrete, on both sides.
#[test]
fn a_wall_that_ends_in_a_garage_has_no_wood_under_it() {
    let (mut m, id) = in_line();
    let w = inside(&mut m, (7.0, 4.0), (10.0, 4.0));
    let ring = [(7.05, 0.1), (11.9, 0.1), (11.9, 6.9), (7.05, 6.9), (7.05, 4.05), (10.0, 4.05), (10.0, 3.95), (7.05, 3.95)];
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.polygon = ring.map(|(x, y)| at(x, y)).to_vec());
    for (name, m) in [("ends free", m.clone()), ("turned", turned(&m, 30.0)), ("round", turned(&m, 180.0))] {
        assert_eq!(in_the_garage(&m, id), Vec::<String>::new(), "{name}");
        assert_eq!(overlaps(name, &members(&m)), Vec::<String>::new());
        assert_eq!(floors(&m).len(), floors(&in_line().0).len(), "{name}");
        let (w, edges) = (m.wall(w).expect("a wall"), concrete(&m, ConcretePart::Edge));
        for k in 1..20 {
            let p = w.start.lerp(w.end, 0.05 + f64::from(k) / 22.0);
            assert_eq!(edges.iter().filter(|c| point_in_polygon(&c.ring, p)).count(), 1, "{name}: {k}");
        }
    }
}

/// Houses without rooms, whose garage is found from its door and the walls round it: that outline goes into the places
/// where walls of two thicknesses meet, and the edge of the floor has steps of a few centimetres there.
#[test]
fn plates_end_at_one_another_beside_a_garage_without_a_room() {
    type Scene = (Vec<(f64, f64)>, f64, [(f64, f64); 2], (f64, bool), (usize, f64));
    let scenes: [Scene; 3] = [
        (
            vec![(0.0, 0.0), (5.68, 0.0), (5.68, -0.4), (11.63, -0.4), (11.63, 5.78), (5.68, 5.78), (5.68, 7.28), (0.0, 7.28)],
            0.2,
            [(5.68, 0.0), (5.68, 5.78)],
            (0.15, true),
            (2, 2.9),
        ),
        (
            vec![(0.0, 0.0), (7.49, 0.0), (7.49, 0.3), (10.9, 0.3), (10.9, 6.85), (7.49, 6.85), (0.0, 6.85)],
            0.3,
            [(7.49, 0.3), (7.49, 6.85)],
            (0.1, true),
            (2, 1.7),
        ),
        (
            vec![(0.0, 0.0), (6.34, 0.0), (10.48, 0.0), (10.48, 3.87), (6.34, 3.87), (6.34, 5.37), (0.0, 5.37)],
            0.25,
            [(6.34, 0.0), (6.34, 3.87)],
            (0.1, false),
            (1, 2.0),
        ),
    ];
    for (k, (corners, outside, [a, b], (thick, exterior), (wall, offset))) in scenes.into_iter().enumerate() {
        let mut m = round(&corners);
        m.walls.iter_mut().for_each(|w| w.thickness = outside);
        m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
        stem(&mut m, 0);
        let id = inside(&mut m, a, b);
        m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| (w.thickness, w.exterior) = (thick, exterior));
        garage_door(&mut m, wall, offset);
        for (name, m) in [("as drawn", m.clone()), ("turned", turned(&m, 30.0))] {
            let list = floors(&m);
            assert!(of(&list, Joist).len() > 10 && said(&m).iter().any(|t| t.contains("without a room")), "{k} {name}: {:?}", said(&m));
            assert_eq!(overlaps(&format!("{k} {name}"), &list), Vec::<String>::new());
            let square = |d: Vec2| d.x.abs().min(d.y.abs()) < 1e-6;
            assert!(name == "turned" || of(&list, Rim).iter().all(|x| square(x.board.along)), "{k} {name}");
        }
    }
}

/// The corners of a house at an angle are rounded to a tenth of a millimetre when they are typed or read from a file.
fn typed(m: &ArchModel, degrees: f64) -> ArchModel {
    let mut m = turned(m, degrees);
    let round = |p: &mut Vec2| *p = Vec2::new((p.x * 1e4).round() / 1e4, (p.y * 1e4).round() / 1e4);
    m.walls.iter_mut().flat_map(|w| [&mut w.start, &mut w.end]).for_each(round);
    m.rooms.iter_mut().flat_map(|r| &mut r.polygon).for_each(round);
    m
}

/// The wall between the two is as thick as the outside walls and in one line with them, or thinner; the garage stands out
/// at one end or at both, or a wall ends free in it: whatever the angle, the floor beside it is the same.
#[test]
fn the_floor_beside_a_garage_is_the_same_at_every_angle() {
    let mut scenes: Vec<(String, ArchModel, ArchId)> = Vec::new();
    for thick in [0.1, 0.15, 0.2, 0.25] {
        for (low, high) in [(0.0, 0.0), (-1.2, 0.0), (1.1, 5.9), (-1.0, 8.2)] {
            let mut corners = vec![(0.0, 0.0), (5.1, 0.0)];
            corners.extend((low != 0.0).then_some((5.1, low)));
            corners.extend([(10.3, low), (10.3, if high == 0.0 { 7.0 } else { high })]);
            corners.extend((high != 0.0).then_some((5.1, high)));
            corners.extend((high != 0.0).then_some((5.1, 7.0)));
            corners.push((0.0, 7.0));
            let high = if high == 0.0 { 7.0 } else { high };
            let mut m = round(&corners);
            m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
            stem(&mut m, 0);
            let (from, to) = (low.max(0.0), high.min(7.0));
            let id = inside(&mut m, (5.1, from), (5.1, to));
            m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.thickness = thick);
            room(&mut m, 0, &rect(0.1, 0.1, 5.1 - thick / 2.0, 6.9));
            let id = room(&mut m, 0, &rect(5.1 + thick.max(if low < 0.0 || high > 7.0 { 0.2 } else { 0.0 }) / 2.0, low + 0.1, 10.2, high - 0.1));
            make_garage(&mut m, id);
            scenes.push((format!("{thick} from {low} to {high}"), m, id));
        }
    }
    for (name, m, id) in scenes {
        let count = |m: &ArchModel| {
            let (list, frame) = (floor(m, 0), HouseFrame::make(m, None));
            ([Joist, Rim, SillPlate].map(|r| of(&list, r).len()), frame.concrete().count(), said(m).len())
        };
        let straight = count(&m);
        assert!(concrete(&m, ConcretePart::Stem).iter().map(|c| (c.z.1 - c.z.0).min(1.0)).sum::<f64>() > 0.0, "{name}: no stem");
        for degrees in [0.0, 17.0, 26.6, 63.4, 90.0, 211.0] {
            let m = typed(&m, degrees);
            let name = format!("{name} at {degrees}");
            assert_eq!(in_the_garage(&m, id), Vec::<String>::new(), "{name}");
            assert_eq!(overlaps(&name, &members(&m)), Vec::<String>::new());
            assert!(loose(&name, &m).is_empty(), "{:?}", loose(&name, &m));
            assert_eq!(count(&m), straight, "{name}");
        }
    }
}

/// Two houses with corners typed in, whose garages have a wall that ends in them, and an outside wall beside the house
/// that is thicker than the others.
#[test]
fn garages_with_typed_corners() {
    let house = |corners: &[(f64, f64)], thick: f64, (a, b): ((f64, f64), (f64, f64)), beside: (f64, bool)| {
        let mut m = round(corners);
        m.walls.iter_mut().for_each(|w| w.thickness = thick);
        m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
        stem(&mut m, 0);
        let id = inside(&mut m, a, b);
        m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| (w.thickness, w.exterior) = beside);
        m
    };
    let garage = |m: &mut ArchModel, ring: &[(f64, f64)]| {
        m.push_room(Room { polygon: ring.iter().map(|(x, y)| at(*x, *y)).collect(), room_type: GARAGE, ..Default::default() })
    };
    let mut two = house(&[(0.0, 0.0), (10.349, 5.975), (6.279, 13.0244), (-4.07, 7.0494)], 0.2, ((6.5039, 3.755), (2.4339, 10.8044)), (0.2, false));
    inside(&mut two, (-0.9102, 4.509), (3.1656, 6.8622));
    inside(&mut two, (-1.0229, 7.3884), (3.0489, 9.7392));
    let first = [
        (0.0366, 0.1366),
        (6.3673, 3.7916),
        (2.9923, 9.6372),
        (-0.9929, 7.3364),
        (-1.0529, 7.4404),
        (2.9323, 9.7412),
        (2.3973, 10.6678),
        (-3.9334, 7.0128),
    ];
    garage(&mut two, &first);
    garage(&mut two, &[(10.2124, 6.0116), (6.2424, 12.8878), (2.5705, 10.7678), (6.5405, 3.8916)]);
    assert_eq!(floors(&two).iter().map(|x| x.key.to_string()).collect::<Vec<_>>(), Vec::<String>::new());
    let corners = [
        (0.0, 0.0),
        (3.6403, 7.2695),
        (4.7133, 6.7322),
        (6.6207, 10.5413),
        (-0.9706, 14.3427),
        (-2.8781, 10.5336),
        (-4.2193, 11.2053),
        (-7.8596, 3.9358),
    ];
    let mut beside = house(&corners, 0.15, ((3.6403, 7.2695), (-2.8781, 10.5336)), (0.2, true));
    garage(&mut beside, &[(4.6798, 6.8328), (6.5201, 10.5078), (-0.9371, 14.2421), (-2.7663, 10.5894), (3.7521, 7.3253), (3.7242, 7.3114)]);
    let list = floors(&beside);
    assert!(of(&list, Joist).len() > 12 && of(&list, Rim).len() >= 4, "{:?}", said(&beside));
    assert_eq!(overlaps("beside", &members(&beside)), Vec::<String>::new());
}

/// Rooms drawn by hand: over the middle of the walls, in the middle of the house, over nothing.
#[test]
fn a_garage_drawn_by_hand_never_panics_and_has_no_joists() {
    for ring in
        [rect(7.0, 0.0, 12.0, 7.0), rect(6.9, -0.2, 12.4, 7.3), rect(8.0, 2.0, 10.0, 4.0), rect(20.0, 0.0, 24.0, 4.0), rect(0.0, 0.0, 12.0, 7.0)]
    {
        let (mut m, id) = in_line();
        m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.polygon = ring.map(|(x, y)| at(x, y)).to_vec());
        assert_eq!(overlaps("by hand", &members(&m)), Vec::<String>::new());
        let inner = crate::poly::offset_polygon(&m.room(id).expect("a garage").polygon, &[0.2; 4], false).expect("a ring");
        assert!(floor(&m, 0).iter().all(|x| depth(&x.board.ring, &inner) < 1e-3), "{ring:?}");
    }
    for bad in [at(f64::NAN, 0.0), at(f64::INFINITY, 1.0), at(1e9, -1e9)] {
        let (mut m, id) = in_line();
        m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.polygon[0] = bad);
        assert!(members(&m).iter().all(|x| x.board.ring.iter().all(|p| p.is_finite())));
    }
}
