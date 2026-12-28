//! How the frames of walls fit one another and what is in them: storeys over one another, corners with an inside wall
//! beside them, plates that lap, headers in low walls, gables to their very ends.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{
    Level, LumberSize, LumberStandard, Opening, OpeningKind, OpeningTop, Roof, RoofDirective, RoofPlane, RoofShape, RoofStyle, Room, Wall,
    WallFraming,
};

use super::wall_tests::{along, at, count, door, heights, inside, members, of, on, round, square, window};
use super::{HouseFrame, Member, MemberRole};
use crate::drawn::turned;
use MemberRole::{Backing, Corner, Cripple, Filler, Header, King, Plate, Sill, Stud, Trimmer};

/// Walls 2.4 high with an everyday door, a window and a garage door in them.
pub(super) fn low() -> ArchModel {
    let mut m = square();
    m.walls.iter_mut().for_each(|w| w.height = 2.4);
    for o in [
        door(0, 1.2, 0.9),
        Opening { kind: OpeningKind::GarageDoor, height: 2.1, ..door(0, 5.0, 4.8) },
        window(2, 2.0, 1.5),
        Opening { sill: 0.3, height: 2.0, ..window(2, 5.0, 1.2) },
    ] {
        m.push_opening(o);
    }
    m
}

/// A house with a corner that turns inwards, and with `wall` an inside wall that goes on from it.
pub(super) fn el(wall: bool) -> ArchModel {
    let mut m = round(&[(0.0, 0.0), (8.0, 0.0), (8.0, 4.0), (4.0, 4.0), (4.0, 8.0), (0.0, 8.0)]);
    if wall {
        inside(&mut m, (0.0, 4.0), (4.0, 4.0));
    }
    (0..5).for_each(|k| drop(m.push_opening(window(k, 2.0, 0.9))));
    m
}

/// One slope over the whole house: a low wall, a high one and two between them.
pub(super) fn shed() -> ArchModel {
    let mut m = square();
    let shape = RoofShape { style: RoofStyle::Shed, ..Default::default() };
    let roof = crate::roof::build_roof(&m, 0, &Roof { shape, ..Default::default() }).expect("a roof");
    m.push_roof(roof);
    (0..4).for_each(|k| drop(m.push_opening(window(k, 2.0, 0.9))));
    m
}

/// Two storeys: the walls of the lower one `height` high, the upper floor at `floor`.
pub(super) fn storeys(height: f64, floor: f64) -> ArchModel {
    let mut m = square();
    m.walls.iter_mut().for_each(|w| w.height = height);
    m.levels = vec![Level { index: 0, ..Default::default() }, Level { index: 1, elevation: floor, ..Default::default() }];
    let upper: Vec<Wall> = m.walls.iter().map(|w| Wall { base_level: 1, height: 2.7, ..w.clone() }).collect();
    upper.into_iter().for_each(|w| drop(m.push_wall(w)));
    m.push_opening(door(5, 2.0, 0.9));
    m
}

/// Two storeys with a garage beside them, its walls `height` high and its front `back` from that of the house: w0 to w3
/// are the lower storey, w4 to w7 the upper one, w8 to w10 the garage.
pub(super) fn garage(height: f64, back: f64, floor: f64) -> ArchModel {
    let mut m = storeys(2.7, floor);
    let c = [(8.0, back), (13.0, back), (13.0, back + 4.5), (8.0, back + 4.5)].map(|(x, y)| at(x, y));
    for k in 0..3 {
        m.push_wall(Wall { height, ..Wall::new(c[k], c[k + 1], 0.2) });
    }
    // The room says which side of its walls is the outer one.
    let polygon = [(8.1, back + 0.1), (12.9, back + 0.1), (12.9, back + 4.4), (8.1, back + 4.4)].map(|(x, y)| at(x, y)).to_vec();
    m.rooms.push(Room { polygon, ..Default::default() });
    m
}

/// A lower storey 3.0 high with another one over its first 5 m, and a window where that ends.
pub(super) fn part() -> ArchModel {
    let mut m = storeys(3.0, 2.7);
    for (k, a, b) in [(4, (0.0, 0.0), (5.0, 0.0)), (5, (5.0, 0.0), (5.0, 6.0)), (6, (5.0, 6.0), (0.0, 6.0))] {
        (m.walls[k].start, m.walls[k].end) = (at(a.0, a.1), at(b.0, b.1));
    }
    m.push_opening(Opening { height: 1.0, ..window(2, 2.9, 1.4) });
    m
}

/// Corners of 45 degrees.
pub(super) fn bay() -> ArchModel {
    round(&[(0.0, 0.0), (3.0, 0.0), (3.9, -0.9), (5.7, -0.9), (6.6, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)])
}

fn top_of(list: &[Member]) -> f64 {
    list.iter().map(|x| x.board.z.1).fold(f64::NEG_INFINITY, f64::max)
}

/// The members of the wall `k`, none when it has no frame.
fn frame(m: &ArchModel, k: usize) -> Vec<Member> {
    HouseFrame::make(m, None).wall(m.walls[k].id).map(|f| f.to_vec()).unwrap_or_default()
}

#[test]
fn an_upper_storey_keeps_its_walls_where_the_lower_ones_reach_into_it() {
    for (height, floor) in [(3.0, 2.7), (2.9, 2.7), (2.7, 2.6), (3.2, 2.7), (2.7, 2.7)] {
        let m = storeys(height, floor);
        let joists = HouseFrame::make(&m, None).joists(1).expect("joists").z.0;
        for k in 0..4 {
            let (lower, upper) = (frame(&m, k), frame(&m, k + 4));
            assert!(count(&upper, Stud) >= 10, "{height} {floor}: w{} has {} pieces", k + 4, upper.len());
            assert!((top_of(&lower) - joists).abs() < 1e-6, "{height} {floor}: w{k} ends at {}", top_of(&lower));
        }
    }
    // A wall through both storeys under one of the upper storey, and a concrete one.
    let mut m = storeys(2.7, 2.7);
    m.walls[0].top_level = Some(1);
    m.walls[1].cast = Some(Default::default());
    m.walls[1].height = 3.0;
    for k in [0, 4, 5, 6, 7] {
        assert!(count(&frame(&m, k), Stud) >= 10, "w{k}");
    }
    let joists = HouseFrame::make(&m, None).joists(1).expect("joists").z.0;
    assert!((top_of(&frame(&m, 0)) - joists).abs() < 1e-6);
}

/// The storey above covers a part of a wall: that part ends under it, the rest goes on up.
#[test]
fn a_wall_is_lower_only_where_another_storey_stands_on_it() {
    let m = part();
    let list = frame(&m, 0);
    let highest = |from: f64, to: f64| {
        let there = list.iter().filter(|x| along(&m, x).0.0 >= from - 1e-6 && along(&m, x).0.1 <= to + 1e-6);
        there.map(|x| x.board.z.1).fold(f64::NEG_INFINITY, f64::max)
    };
    // The end of the upper wall is half its thickness past its line.
    let joists = HouseFrame::make(&m, None).joists(1).expect("joists").z.0;
    assert!((highest(-0.1, 5.1) - joists).abs() < 1e-6 && (highest(5.1, 8.1) - 3.0).abs() < 1e-6, "{} {}", highest(-0.1, 5.1), highest(5.1, 8.1));
    assert!((4..8).all(|k| count(&frame(&m, k), Stud) >= 8));
}

/// The same where a wall of the lower storey goes up through both and on past the upper one.
#[test]
fn a_wall_through_both_storeys_does_not_hide_the_outline_of_the_upper_one() {
    let mut m = part();
    m.walls[0].top_level = Some(1);
    let w = inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    m.walls.iter_mut().filter(|x| x.id == w).for_each(|x| x.height = 3.0);
    let list = frame(&m, 8);
    let under = list.iter().filter(|x| along(&m, x).0.0 < 5.0).map(|x| x.board.z.1).fold(0.0, f64::max);
    let joists = HouseFrame::make(&m, None).joists(1).expect("joists").z.0;
    assert!((under - joists).abs() < 1e-6 && (top_of(&list) - 3.0).abs() < 1e-6, "{under} {}", top_of(&list));
}

/// Where the top of a wall steps down both ends of the plates have a stud under them, over a window a short one.
#[test]
fn both_ends_of_the_plates_stand_on_something_where_the_top_steps() {
    let m = part();
    // From the start of each wall.
    for (k, step) in [(0, 5.1), (2, 2.9)] {
        let list = frame(&m, k);
        let upright = |x: &&Member| x.board.along == cadcraft_geom::Vec2::ZERO && x.key.role != Trimmer;
        let ends: Vec<_> = list.iter().filter(upright).map(|x| (along(&m, x).0, x.board.z.1)).collect();
        let high = |left: bool| {
            let there = ends.iter().filter(|(u, _)| (if left { u.1 } else { u.0 } - step).abs() < 1e-6);
            there.map(|(_, z)| *z).fold(0.0, f64::max)
        };
        // The lower part ends at the joists of the floor over it.
        let joists = HouseFrame::make(&m, None).joists(1).expect("joists").z.0;
        let (left, right) = if k == 0 { (joists, 3.0) } else { (3.0, joists) };
        assert!((high(true) - (left - 0.076)).abs() < 1e-6 && (high(false) - (right - 0.076)).abs() < 1e-6, "w{k}: {} {}", high(true), high(false));
    }
}

/// What stands beside a house does not change its upper storey, and gets whole plates, however high it is.
#[test]
fn a_garage_beside_two_storeys_has_whole_plates_and_leaves_the_upper_one_as_it_is() {
    for floor in [2.7, 2.85] {
        for standard in [LumberStandard::NorthAmerican, LumberStandard::Metric] {
            let set = |mut m: ArchModel| {
                m.frame.iter_mut().for_each(|f| f.standard = standard);
                m
            };
            let alone = set(storeys(2.7, floor));
            for height in [2.4, 2.7, 2.9, 3.0, 3.2] {
                for back in [0.0, 0.06, 0.15, 0.5, -0.06, -0.15] {
                    let m = set(garage(height, back, floor));
                    for m in [turned(&m, |k| k >= 8), m] {
                        for k in 4..8 {
                            assert_eq!(frame(&m, k), frame(&alone, k), "{height} high, {back} back, floor {floor}: w{k}");
                        }
                        for (k, x) in (8..11).flat_map(|k| frame(&m, k).into_iter().map(move |x| (k, x))) {
                            assert!(x.key.role != Plate || x.length > 4.0, "{height} high, {back} back: {} is {:.3} long in w{k}", x.key, x.length);
                        }
                    }
                }
            }
        }
    }
}

/// An outside wall much lower than the inside wall it crosses ends on both sides of it.
#[test]
fn a_low_outside_wall_does_not_cut_a_high_inside_one_in_two() {
    for height in [0.9, 2.0] {
        let mut m = ArchModel { frame: square().frame, ..Default::default() };
        inside(&mut m, (0.0, 0.0), (6.0, 0.0));
        m.push_wall(Wall { height, ..Wall::new(at(3.0, -3.0), at(3.0, 3.0), 0.2) });
        assert_eq!((count(&on(&m, 0), Plate), count(&on(&m, 1), Plate)), (3, 6), "{height}");
    }
}

/// A garden wall of concrete runs through the house: the frame over it is one, and that is said.
#[test]
fn a_low_wall_without_studs_does_not_cut_a_high_one_in_two() {
    let mut m = square();
    let low = m.push_wall(Wall { height: 0.9, cast: Some(Default::default()), ..Wall::new(at(4.0, -3.0), at(4.0, 3.0), 0.2) });
    let all = HouseFrame::make(&m, None);
    let list = all.wall(m.walls[0].id).expect("framed").to_vec();
    assert_eq!(count(&list, Plate), 3);
    assert!(
        all.notes().any(|n| n.wall == m.walls[0].id && n.text.contains(&cadcraft_doc::arch::wall_label(low))),
        "{:?}",
        all.notes().collect::<Vec<_>>()
    );
    // One as high as the house does.
    m.walls[4].height = 2.7;
    assert!(count(&on(&m, 0), Plate) >= 5);
}

#[test]
fn an_opening_leaves_room_for_the_unit_and_a_finger_round_it() {
    let m = low();
    let list = on(&m, 0);
    // The jambs of a door stand half their width outside its size.
    let trimmers: Vec<_> = of(&list, Trimmer).into_iter().filter(|x| along(&m, x).0.1 < 2.0).collect();
    let (left, right) = (along(&m, trimmers[0]).0.1, along(&m, trimmers[1]).0.0);
    assert!((right - left - (0.9 + 0.06 + 0.02)).abs() < 1e-6, "{left} {right}");
    let header = of(&list, Header).into_iter().filter(|x| along(&m, x).0.1 < 2.0).map(|x| x.board.z.0).fold(9.0, f64::min);
    assert!(header >= 2.05 + 0.01 - 1e-9 && header < 2.05 + 0.05, "{header}");
}

/// With walls 2.4 high there is room for real headers over everyday doors and windows.
#[test]
fn headers_in_low_walls_are_as_deep_as_there_is_room_and_tight_under_the_plates() {
    let m = low();
    let under = 2.4 - 2.0 * 0.038;
    let sizes = |k: usize, from: f64, to: f64| {
        let list = on(&m, k);
        let there = |x: &&Member| along(&m, x).0.0 > from && along(&m, x).0.1 < to;
        let boards: Vec<Member> = of(&list, Header).into_iter().filter(there).cloned().collect();
        let names: Vec<String> = boards.iter().map(|x| x.size.to_string()).collect();
        (names, top_of(&boards))
    };
    assert_eq!(sizes(0, 0.0, 2.2).0, ["2x8"; 2]);
    let (garage, top) = sizes(0, 2.2, 8.0);
    assert_eq!(garage, ["2x8"; 3]);
    assert!((top - under).abs() < 1e-6, "{top}");
    assert_eq!(sizes(2, 0.0, 3.5).0, ["2x8"; 2]);
}

/// Under a slope there is one header over an opening, also where it goes up a little to the plates.
#[test]
fn under_a_slope_an_opening_has_one_header_and_no_stubs_over_it() {
    let mut m = square();
    for i in [1, 3] {
        m.walls[i].roof_directive = RoofDirective::Gable;
    }
    let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    let with = |o: Opening| {
        let mut m = m.clone();
        let id = m.push_opening(o);
        let all = HouseFrame::make(&m, None);
        let list = all.wall(m.walls[1].id).expect("framed").to_vec();
        for x in of(&list, Cripple) {
            assert!(x.length >= 0.05 - 1e-9, "{} is {:.3} high", x.key, x.length);
        }
        let said = all.round(m.openings.iter().find(|o| o.id == id).expect("there")).and_then(|r| r.header.clone());
        (of(&list, Header).into_iter().cloned().collect::<Vec<_>>(), said)
    };
    for k in 0..40 {
        let over = 0.01 * f64::from(k);
        let (headers, _) = with(Opening { top: OpeningTop::Roof, roof_offset: over, ..window(1, 1.8, 1.2) });
        assert!(headers.len() <= 1, "{over}: {:?}", headers.iter().map(|x| x.key.to_string()).collect::<Vec<_>>());
        for (height, width) in [(1.5, 0.8), (1.7, 0.8), (1.9, 0.8), (1.6, 2.4)] {
            let offset = 0.6 + width / 2.0 + over;
            let (headers, said) = with(Opening { height, ..window(1, offset, width) });
            let Some((size, _)) = said else { continue };
            let same = headers.iter().all(|x| x.size == LumberSize { plies: 1, ..size.clone() });
            assert!(
                same && headers.len() == size.plies as usize,
                "{height} at {offset}: {size:?} {:?}",
                headers.iter().map(|x| x.size.to_string()).collect::<Vec<_>>()
            );
        }
    }
}

/// No slot and no block of a finger's height between a header and the plates.
#[test]
fn between_a_header_and_the_plates_is_nothing_or_something_one_can_make() {
    let mut seen = 0;
    for height in [2.4, 2.5, 2.55, 2.6, 2.7, 3.0] {
        for tall in [1.1, 1.2, 1.25, 1.3, 1.4, 1.5] {
            let mut m = square();
            m.walls.iter_mut().for_each(|w| w.height = height);
            m.push_opening(Opening { height: tall, ..window(0, 4.0, 1.2) });
            let list = on(&m, 0);
            let under = height - 2.0 * 0.038;
            for x in list.iter().filter(|x| x.board.along == cadcraft_geom::Vec2::ZERO) {
                assert!(x.length >= 0.05 - 1e-9, "{height} {tall}: {} is {:.3} high", x.key, x.length);
            }
            let boards: Vec<Member> = of(&list, Header).into_iter().cloned().collect();
            let high = |x: &Member| x.board.z.0 > 2.0 + 1e-6;
            let top = top_of(&boards.iter().chain(list.iter().filter(|x| x.key.role == Filler && high(x))).cloned().collect::<Vec<_>>());
            assert!(
                boards.is_empty() || (under - top).abs() < 1e-6 || under - top >= 0.1 - 1e-9,
                "{height} {tall}: {:.3} over the header",
                under - top
            );
            // What carries it reaches it.
            let foot = boards.iter().map(|x| x.board.z.0).fold(under, f64::min);
            assert!(of(&list, Trimmer).iter().all(|t| (t.board.z.1 - foot).abs() < 1e-6), "{height} {tall}");
            seen += usize::from(!boards.is_empty());
        }
    }
    assert!(seen > 30, "{seen}");
    // No room for a header: what stands beside the window goes up to the plates.
    let mut m = square();
    m.push_opening(Opening { sill: 0.25, height: 2.35, ..window(0, 4.0, 1.2) });
    let list = on(&m, 0);
    assert_eq!(count(&list, Header), 0);
    assert!(of(&list, Trimmer).iter().all(|t| (t.board.z.1 - (2.7 - 0.076)).abs() < 1e-6));
}

#[test]
fn under_a_very_low_sill_lies_a_strip_and_no_block() {
    let mut m = square();
    m.push_opening(Opening { sill: 0.1, ..window(0, 4.0, 1.2) });
    let list = on(&m, 0);
    assert_eq!((count(&list, Sill), of(&list, Cripple).iter().filter(|x| x.board.z.0 < 0.2).count()), (1, 0));
}

/// The two boards of a wide opening's header stand on two trimmers at each end.
#[test]
fn a_wide_opening_has_two_trimmers_on_each_side() {
    let trimmers = |width: f64| {
        let mut m = square();
        m.walls.iter_mut().for_each(|w| w.height = 3.0);
        m.push_opening(door(0, 4.0, width));
        (count(&on(&m, 0), Trimmer), count(&on(&m, 0), King))
    };
    assert_eq!((trimmers(0.9), trimmers(2.4), trimmers(2.6), trimmers(4.9)), ((2, 2), (2, 2), (4, 2), (4, 2)));
    // A wide passage inside, in a wall that carries nothing, needs one.
    let mut m = square();
    inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    m.push_opening(door(4, 4.0, 3.0));
    assert_eq!(count(&on(&m, 4), Trimmer), 2);
}

#[test]
fn the_plates_of_a_gable_run_to_the_corner_in_one_piece() {
    let mut m = square();
    for i in [1, 3] {
        m.walls[i].roof_directive = RoofDirective::Gable;
    }
    let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    for m in crate::drawn::every_way(&m).into_iter().chain([m.clone(), shed()]) {
        for k in 0..4 {
            for x in of(&on(&m, k), Plate) {
                assert!(x.length > 1.0, "w{k}: {} is {:.3} long", x.key, x.length);
            }
        }
    }
}

/// Two slopes of unlike pitch leave a wedge over the corner of the walls: the plates run on under it.
#[test]
fn a_wedge_over_a_corner_gets_no_plates_of_its_own() {
    let mut m = square();
    m.walls[1].roof_pitch = Some(10.0);
    m.walls[3].roof_pitch = Some(4.0);
    let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    let bends = (0..4).filter(|k| crate::wall_top::roof_top_polyline(&m, &m.walls[*k], 0.0, 2.7).is_some()).count();
    assert!(bends > 0, "the roof bends the top of some wall");
    for k in 0..4 {
        for x in of(&on(&m, k), Plate) {
            assert!(x.length > 0.3, "w{k}: {} is {:.3} long", x.key, x.length);
        }
    }
}

/// Where the two slopes meet there is a stud under the plates.
#[test]
fn a_gable_has_a_stud_under_its_peak() {
    let mut m = round(&[(0.0, 0.0), (10.0, 0.0), (10.0, 7.0), (0.0, 7.0)]);
    for i in [1, 3] {
        m.walls[i].roof_directive = RoofDirective::Gable;
    }
    let roof = crate::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    let under_peak = |m: &ArchModel, role| {
        let list = on(m, 1);
        of(&list, role).iter().filter(|x| (along(m, x).0.0 + along(m, x).0.1) / 2.0 - 3.5 < 1e-3 && along(m, x).0.1 > 3.5).count()
    };
    assert_eq!(under_peak(&m, Stud), 1);
    // Over a window it is a short one.
    m.push_opening(window(1, 3.5, 1.2));
    assert_eq!((under_peak(&m, Stud), under_peak(&m, Cripple)), (0, 1));
}

/// A gambrel bends on both sides of its peak too: the plates are in pieces there, with a stud under each joint.
#[test]
fn every_bend_of_a_wall_s_top_has_a_stud_under_it() {
    let mut m = square();
    let shape = RoofShape { style: RoofStyle::Gambrel, ..Default::default() };
    let roof = crate::roof::build_roof(&m, 0, &Roof { shape, pitch_rise: 10.0, ..Default::default() }).expect("a roof");
    m.push_roof(roof);
    let mut seen = 0;
    for k in 0..4 {
        let list = on(&m, k);
        let middle = |x: &Member| (along(&m, x).0.0 + along(&m, x).0.1) / 2.0;
        // Where one of the upper plates ends and the next one goes on.
        let plates: Vec<_> = of(&list, Plate).into_iter().filter(|x| x.board.z.0 > 1.0).map(|x| along(&m, x).0).collect();
        for joint in plates.iter().map(|u| u.1).filter(|u| plates.iter().any(|v| (v.0 - u).abs() < 1e-6)) {
            assert!(of(&list, Stud).iter().any(|x| (middle(x) - joint).abs() < 1e-3), "w{k}: none at {joint:.3}");
            seen += 1;
        }
    }
    assert!(seen >= 6, "{seen}");
}

/// An inside wall that goes on from a corner of the house ends against that corner; the corner is as it is without it.
#[test]
fn an_inside_wall_does_not_take_the_place_of_an_outside_corner() {
    for turn in 0..2 {
        let build = |wall: bool| {
            let mut m = el(wall);
            if turn == 1 {
                // The same inside wall in line with the other outside wall.
                if wall {
                    (m.walls[6].start, m.walls[6].end) = (at(4.0, 0.0), at(4.0, 4.0));
                }
            }
            m
        };
        let (with, without) = (build(true), build(false));
        let corner = |m: &ArchModel| {
            let mut all: Vec<String> = [2, 3]
                .iter()
                .flat_map(|k| on(m, *k))
                .filter(|x| matches!(x.key.role, Corner | Plate) && x.board.ring.iter().any(|p| p.dist(at(4.0, 4.0)) < 0.2))
                .map(|x| format!("{:?} {:?}", x.key.role, x.board.ring))
                .collect();
            all.sort();
            all
        };
        assert_eq!(corner(&with), corner(&without), "{turn}");
        assert_eq!(on(&with, 2).iter().chain(&on(&with, 3)).filter(|x| x.key.role == Corner && x.board.ring[0].dist(at(4.0, 4.0)) < 0.4).count(), 3);
        // It ends at the studs of the corner, with no slot.
        let near: f64 = on(&with, 6).iter().flat_map(|x| x.board.ring.clone()).map(|p| p.dist(at(3.913, 3.913))).fold(9.0, f64::min);
        assert!(near < 0.06, "{near}");
    }
}

/// The upper one of two top plates goes over the joint below it, at corners and where a wall ends on another one.
#[test]
fn the_upper_top_plate_laps_over_every_joint_of_the_lower_one() {
    let mut m = square();
    inside(&mut m, (4.0, 0.0), (4.0, 6.0));
    let all = members(&m);
    let row = |high: bool| -> Vec<&Member> {
        let z = if high { 2.7 } else { 2.7 - 0.038 };
        all.iter().filter(|x| x.key.role == Plate && (x.board.z.1 - z).abs() < 1e-6).collect()
    };
    let holds = |x: &Member, x0: f64, y0: f64| {
        let e = |d: cadcraft_geom::Vec2| crate::panelling::extent(&x.board.ring, d);
        let ((a, b), (c, d)) = (e(at(1.0, 0.0)), e(at(0.0, 1.0)));
        a < x0 && x0 < b && c < y0 && y0 < d
    };
    // In each corner, and where the inside wall meets both long ones: who has the place in both rows.
    for (x, y) in [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0), (4.0, 0.0), (4.0, 6.0)] {
        let who = |high| {
            let there: Vec<_> = row(high).into_iter().filter(|b| holds(b, x, y)).map(|b| b.key.host.id).collect();
            assert_eq!(there.len(), 1, "{x} {y} {high}: {there:?}");
            there[0]
        };
        assert_ne!(who(false), who(true), "{x} {y}");
    }
    // With one plate there is nothing to lap, and nothing is cut.
    m.walls.iter_mut().for_each(|w| w.framing = Some(Box::new(WallFraming { top_plates: Some(1), ..Default::default() })));
    assert!((0..5).all(|k| count(&on(&m, k), Plate) == 2));
    // Neither does a plate lap over a wall of another height.
    let mut m = square();
    let low = inside(&mut m, (4.0, 0.0), (4.0, 6.0));
    m.walls.iter_mut().filter(|w| w.id == low).for_each(|w| w.height = 2.4);
    assert_eq!((count(&on(&m, 0), Plate), count(&on(&m, 4), Plate)), (3, 3));
}

#[test]
fn no_stud_of_the_layout_stands_between_the_studs_of_a_corner() {
    // The length runs through every place the layout can end in.
    for k in 0..45 {
        let long = 6.0 + 0.01 * f64::from(k);
        let m = round(&[(0.0, 0.0), (long, 0.0), (long, 5.0), (0.0, 5.0)]);
        for w in 0..4 {
            let list = on(&m, w);
            let mids = |role| of(&list, role).iter().map(|x| (along(&m, x).0.0 + along(&m, x).0.1) / 2.0).collect::<Vec<f64>>();
            let corners = mids(Corner);
            for u in mids(Stud) {
                let squeezed = corners.iter().any(|c| (c - u).abs() < 0.038 + 0.012 - 1e-6)
                    || corners.iter().any(|a| corners.iter().any(|b| *a < u && u < *b && b - a < 0.2));
                assert!(!squeezed, "{long} w{w}: a stud at {u:.3} beside {corners:.3?}");
            }
        }
    }
}

/// At a corner that is not square the plates are cut to one another: no wedge stays open between them.
#[test]
fn the_plates_of_slanted_corners_are_cut_to_meet() {
    let corner = |degrees: f64| {
        let a = (180.0 - degrees).to_radians();
        let mut m = ArchModel { frame: square().frame, ..Default::default() };
        for (p, q) in [(at(0.0, 0.0), at(4.0, 0.0)), (at(4.0, 0.0), at(4.0 + 4.0 * a.cos(), 4.0 * a.sin()))] {
            m.push_wall(Wall { height: 2.7, ..Wall::new(p, q, 0.2) });
        }
        m
    };
    for degrees in [60.0, 75.0, 105.0, 120.0, 135.0, 150.0, 165.0] {
        let m = corner(degrees);
        let foot = |k: usize| on(&m, k).into_iter().find(|x| x.key.role == Plate && x.board.z.0 < 1e-9).expect("a foot plate").board.ring;
        let (a, b) = (foot(0), foot(1));
        // One end of the second plate lies along an edge of the first over its whole width.
        let edge = |p: cadcraft_geom::Vec2| {
            let ends = a.iter().zip(a.iter().cycle().skip(1));
            ends.map(|(s, e)| crate::poly::point_segment_dist(p, *s, *e)).fold(9.0, f64::min)
        };
        let touching = b.iter().filter(|p| edge(**p) < 1e-3).count();
        assert!(touching >= 2 || a.iter().filter(|p| b.iter().any(|q| q.dist(**p) < 1e-3)).count() >= 2, "{degrees}: {a:?} {b:?}");
    }
}

/// A wall that carries another storey is level, whatever roof leans on it.
#[test]
fn a_wall_under_another_storey_has_level_plates() {
    let mut m = storeys(3.0, 3.05);
    // A lower roof from the side against the wall w1, its slopes ending on it.
    let c = [(8.0, 1.0), (13.0, 1.0), (13.0, 5.0), (8.0, 5.0)];
    for (p, q) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[3])] {
        m.push_wall(Wall { height: 2.4, ..Wall::new(at(p.0, p.1), at(q.0, q.1), 0.2) });
    }
    let plane = |y0: f64, y1: f64| RoofPlane {
        ring: vec![at(7.9, y0), at(13.4, y0), at(13.4, y1), at(7.9, y1)],
        base_edge: [7.9, y0, 13.4, y0],
        slope: 0.5,
        eave_z: 2.4,
        ..Default::default()
    };
    m.push_roof(Roof { planes: vec![plane(0.6, 3.0), plane(5.4, 3.0)], ..Default::default() });
    let list = on(&m, 1);
    let joists = HouseFrame::make(&m, None).joists(1).expect("joists").z.0;
    for x in of(&list, Plate) {
        let ends = x.board.ring.iter().map(|p| heights(&x.board, *p).1);
        let (lo, hi) = ends.fold((9.0f64, -9.0f64), |(a, b), z| (a.min(z), b.max(z)));
        assert!(hi - lo < 1e-6 && ((joists - hi < 0.05 && hi < joists + 1e-6) || hi < 0.05), "{}: {lo} {hi}", x.key);
    }
    let bare = of(&list, Backing);
    assert!(bare.iter().all(|x| x.length > joists - 0.15), "{:?}", bare.iter().map(|x| x.length).collect::<Vec<_>>());
}
