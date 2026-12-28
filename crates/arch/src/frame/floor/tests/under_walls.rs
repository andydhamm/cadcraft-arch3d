//! Double joists under inside walls that run along the joists.

use super::cases::{count, longest, members, said, set, sound, spaced, stacked, turned_to};
use super::*;
use crate::drawn::every_way;
use crate::frame::wall_tests::door;

/// Two storeys, 10 by 6 m: the joists of both floors run along y.
fn plain() -> ArchModel {
    stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 6.0), (0.0, 6.0)])
}

/// An inside wall on the upper floor.
fn above(m: &mut ArchModel, a: (f64, f64), b: (f64, f64)) -> ArchId {
    let id = inside(m, a, b);
    m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| (w.base_level, w.height) = (1, 2.4));
    id
}

fn with(walls: &[((f64, f64), (f64, f64))]) -> ArchModel {
    let mut m = plain();
    walls.iter().for_each(|(a, b)| drop(above(&mut m, *a, *b)));
    m
}

/// The joists of the upper floor by the middle of each, and from where to where it goes.
fn joists(m: &ArchModel) -> Vec<(f64, f64, f64)> {
    let list = floor(m, 1);
    let one = |x: &&Member| {
        let (d, r) = (Vec2::Y, &x.board.ring);
        let (u, v) = crate::panelling::extent(r, d);
        (crate::poly::centre(r).x, u, v)
    };
    let mut out: Vec<(f64, f64, f64)> = of(&list, Joist).iter().filter(|x| x.board.along.x.abs() < 0.1).map(one).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out
}

/// The joists that lie side by side with another one for all of their length: the middle between the two.
fn doubles(m: &ArchModel) -> Vec<(f64, f64, f64)> {
    let all = joists(m);
    let w = 0.038;
    let pair = |(a, b): (&(f64, f64, f64), &(f64, f64, f64))| {
        ((b.0 - a.0 - w).abs() < 1e-6 && (a.1 - b.1).abs() < 0.05 && (a.2 - b.2).abs() < 0.05).then_some(((a.0 + b.0) / 2.0, a.1, a.2))
    };
    all.iter().flat_map(|a| all.iter().map(move |b| (a, b))).filter_map(pair).collect()
}

/// The joists on the layout, without those that are there for a wall.
fn layout(m: &ArchModel) -> Vec<f64> {
    let mut xs: Vec<f64> = joists(m).iter().map(|j| (j.0 * 1e4).round() / 1e4).collect();
    xs.dedup();
    xs
}

#[test]
fn a_wall_between_two_joists_stands_on_two_of_its_own() {
    let bare = plain();
    assert!(doubles(&bare).is_empty());
    for x in [2.3, 3.0, 4.5, 6.62, 7.1] {
        let m = with(&[((x, 0.0), (x, 6.0))]);
        let two = doubles(&m);
        assert_eq!(two.len(), 1, "{x}: {two:?}");
        // From rim to rim, under the timber of the wall.
        assert!((two[0].0 - x).abs() < 0.06 && two[0].1 < 0.0 && two[0].2 > 6.0, "{x}: {two:?}");
        // The others keep their layout.
        assert!(layout(&bare).iter().all(|x| layout(&m).contains(x)), "{x}");
        assert!([1, 2].contains(&(joists(&m).len() - joists(&bare).len())), "{x}");
        sound("one wall", &m);
        assert_eq!(said(&m), said(&bare));
    }
}

#[test]
fn a_joist_that_lies_under_the_wall_already_is_doubled() {
    let bare = plain();
    let at = layout(&bare)[7];
    for off in [-0.05, -0.02, 0.0, 0.02, 0.05] {
        let m = with(&[((at + off, 0.0), (at + off, 6.0))]);
        assert_eq!((joists(&m).len(), doubles(&m).len()), (joists(&bare).len() + 1, 1), "{off}");
        // On the side the wall is on.
        assert!((doubles(&m)[0].0 - at) * off >= 0.0 && layout(&m).contains(&at), "{off}: {:?}", doubles(&m));
        sound("over a joist", &m);
    }
}

/// How nearly parallel counts is what counts for the edges of the floor: 0.02 as a sine.
#[test]
fn a_wall_that_is_not_along_the_joists_gets_none() {
    for (over, there) in [(0.0, 1), (0.05, 1), (0.11, 1), (0.13, 0), (0.5, 0), (3.0, 0)] {
        let m = with(&[((3.0, 0.0), (3.0 + over, 6.0))]);
        assert_eq!(doubles(&m).len(), there, "{over}");
    }
    assert!(doubles(&with(&[((0.0, 3.0), (10.0, 3.0))])).is_empty());
    // Whichever way it was drawn.
    let m = with(&[((3.03, 0.0), (3.0, 6.0)), ((5.0, 6.0), (5.0, 2.0))]);
    let list = |m: &ArchModel| joists(m).iter().map(|j| format!("{:.6?}", j)).collect::<Vec<_>>();
    assert!(every_way(&m).iter().all(|o| list(o) == list(&m)));
}

/// A door is part of its wall, a wall shorter than 0.6 m gets none, and one that ends in the room has them all the way to
/// what the joists rest on.
#[test]
fn doors_and_short_walls() {
    let mut m = with(&[((3.0, 0.0), (3.0, 6.0))]);
    let without = joists(&m);
    m.push_opening(door(m.walls.len() - 1, 3.0, 0.9));
    assert_eq!(joists(&m), without);
    for (len, there) in [(0.4, 0), (0.59, 0), (0.61, 1), (2.0, 1)] {
        let m = with(&[((3.0, 2.0), (3.0, 2.0 + len))]);
        assert_eq!(doubles(&m).len(), there, "{len}");
        assert!(doubles(&m).iter().all(|d| d.2 - d.1 > 6.0), "{len}");
    }
}

/// Over a wall that carries the joists the two are cut as the others are, and only the stretch the wall stands on has two.
#[test]
fn only_the_stretch_between_two_supports_that_the_wall_stands_on_has_two() {
    let mut m = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)]);
    inside(&mut m, (0.0, 4.0), (10.0, 4.0));
    for x in [3.0, 4.03, 5.2] {
        for (from, to, want) in [(0.0, 8.0, 2), (0.0, 4.0, 1), (4.0, 8.0, 1), (0.0, 4.4, 1), (0.0, 4.7, 2), (3.8, 8.0, 1)] {
            let mut m = m.clone();
            above(&mut m, (x, from), (x, to));
            let two = doubles(&m);
            assert_eq!(two.len(), want, "{x}: {from} to {to}: {two:?}");
            assert!(two.iter().all(|d| d.2 - d.1 < 4.2), "{two:?}");
            sound("over a wall across", &m);
        }
    }
}

/// Right over a bearing wall or a beam that runs the same way that one carries the wall: a joist between the two is
/// enough. A wall below that nobody says carries something counts for nothing, and moving it changes nothing in the floor.
#[test]
fn a_wall_right_over_a_bearing_one_or_a_beam_needs_one_joist() {
    let beam = |m: &mut ArchModel, from: f64, to: f64| {
        m.push_beam(Beam { start: at(3.0, from), end: at(3.0, to), bottom: Some(2.447 - 0.24), ..Default::default() });
    };
    let says = |m: &mut ArchModel, id: ArchId, bearing: Option<bool>| {
        m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.framing = Some(Box::new(WallFraming { bearing, ..Default::default() })));
    };
    let bare = plain();
    let one = |m: &ArchModel| {
        let near: Vec<_> = joists(m).into_iter().filter(|j| (j.0 - 3.0).abs() < 0.06).collect();
        (doubles(m).len(), near.len(), joists(m).len() - joists(&bare).len())
    };
    let mut over_a_wall = with(&[((3.0, 0.0), (3.0, 6.0))]);
    let id = inside(&mut over_a_wall, (3.0, 0.0), (3.0, 6.0));
    says(&mut over_a_wall, id, Some(true));
    assert_eq!(one(&over_a_wall), (0, 1, 1));
    sound("over a wall", &over_a_wall);
    let mut over_a_beam = with(&[((3.0, 0.0), (3.0, 6.0))]);
    beam(&mut over_a_beam, 0.1, 5.9);
    assert_eq!(one(&over_a_beam), (0, 1, 1));
    for bearing in [None, Some(false)] {
        says(&mut over_a_wall, id, bearing);
        assert_eq!(one(&over_a_wall).0, 1, "{bearing:?}");
        let list = joists(&over_a_wall);
        let mut moved = over_a_wall.clone();
        moved.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.end.x += 0.25);
        assert_eq!(joists(&moved), list, "{bearing:?}");
        // The floor is not even laid out again.
        let room = over_a_wall.rooms.iter().find(|r| r.level == 1).expect("a room").id;
        let first = HouseFrame::make(&over_a_wall, None);
        let next = HouseFrame::make(&moved, Some(first.clone()));
        assert!(first.floor(room).zip(next.floor(room)).is_some_and(|(a, b)| std::ptr::eq(a.as_ptr(), b.as_ptr())), "{bearing:?}");
    }
    // Nor does one beside it, nor one under a part of it alone.
    for (a, b) in [((3.2, 0.0), (3.2, 6.0)), ((3.0, 0.0), (3.0, 4.0))] {
        let mut m = with(&[((3.0, 0.0), (3.0, 6.0))]);
        let id = inside(&mut m, a, b);
        says(&mut m, id, Some(true));
        assert_eq!(one(&m).0, 1, "{a:?} {b:?}");
    }
    // Where a joist of the layout lies over the wall below nothing is added.
    let at = layout(&bare)[7];
    let mut there = with(&[((at, 0.0), (at, 6.0))]);
    let id = inside(&mut there, (at, 0.0), (at, 6.0));
    says(&mut there, id, Some(true));
    assert_eq!(joists(&there), joists(&bare));
}

/// Two walls side by side have two each; where those would stand in one another they share them.
#[test]
fn walls_side_by_side() {
    for apart in [0.05, 0.07, 0.08, 0.1, 0.12, 0.15, 0.2, 0.3, 0.41, 0.6] {
        for x in [2.3, 3.0, 3.1, 3.2] {
            let m = with(&[((x, 0.0), (x, 6.0)), ((x + apart, 0.0), (x + apart, 6.0))]);
            let under = |x: f64| joists(&m).iter().filter(|j| (j.0 - x).abs() < 0.09 && j.2 - j.1 > 5.0).count();
            assert!(under(x) >= 2 && under(x + apart) >= 2, "{x} {apart}: {:?}", joists(&m));
            assert_eq!(overlaps("side by side", &floor(&m, 1)), Vec::<String>::new());
        }
    }
    // One goes on where the other ends.
    let m = with(&[((3.0, 0.0), (3.0, 2.5)), ((3.0, 3.5), (3.0, 6.0))]);
    assert_eq!(doubles(&m).len(), 1);
}

/// Beside a hole its own double joists are under the wall; one that ends over a hole has its two up to the header.
#[test]
fn walls_at_holes_and_at_a_slanted_edge() {
    let hole = |m: &mut ArchModel, r: [(f64, f64); 4]| {
        let id = room(m, 1, &r);
        m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.room_type = RoomType::OpenBelow);
    };
    let mut beside = plain();
    hole(&mut beside, rect(3.0, 1.0, 5.0, 4.0));
    let bare = count(&beside, 1, Joist);
    above(&mut beside, (2.95, 0.0), (2.95, 6.0));
    assert_eq!(count(&beside, 1, Joist), bare);
    sound("beside a hole", &beside);
    let mut over = plain();
    hole(&mut over, rect(3.0, 1.5, 5.0, 4.0));
    above(&mut over, (4.1, 0.0), (4.1, 6.0));
    let two = doubles(&over);
    assert!(two.len() == 2 && two.iter().any(|d| d.2 < 1.5) && two.iter().any(|d| d.1 > 4.0), "{two:?}");
    sound("over a hole", &over);
    let mut slanted = stacked(&[(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (7.0, 6.0), (0.0, 6.0)]);
    above(&mut slanted, (8.55, 0.0), (8.55, 4.9));
    let two = joists(&slanted).into_iter().filter(|j| (j.0 - 8.55).abs() < 0.06).count();
    assert_eq!(two, 2);
    sound("at a slant", &slanted);
}

/// A header that ends in the place of one of the two boards parts that one alone: the other lies there once.
#[test]
fn a_board_that_goes_on_past_what_parts_the_other_lies_there_once() {
    for x in [1.9, 2.0, 2.27, 2.3, 2.34, 4.98, 5.02, 5.06] {
        for over in [-0.08, 0.0, 0.08] {
            let mut m = plain();
            let id = room(&mut m, 1, &rect(2.35, 2.0, 5.0, 3.1));
            m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.room_type = RoomType::OpenBelow);
            above(&mut m, (x, 0.0), (x + over, 6.0));
            assert_eq!(overlaps(&format!("{x} {over}"), &floor(&m, 1)), Vec::<String>::new());
        }
    }
}

/// The double boards at the edge of a room of its own way take the place of one of the two for a part of a wall that is a
/// little off the way of the joists: the joist of the layout goes on past them, and lies there once.
#[test]
fn the_joist_that_is_doubled_lies_there_once() {
    let mut wrong = Vec::new();
    for k in 0..24 {
        let x = 4.6 + 0.05 * f64::from(k);
        for over in [0.0, 0.05, 0.09, -0.09] {
            let mut m = plain();
            m.frame = Some(FrameSettings { enabled: true, joist_spacing: Some(0.6096), ..Default::default() });
            m.rooms.retain(|r| r.level == 0);
            let left = room(&mut m, 1, &[(0.1, 0.1), (x - 0.06, 0.1), (x + over - 0.06, 5.9), (0.1, 5.9)]);
            room(&mut m, 1, &[(x + 0.06, 0.1), (9.9, 0.1), (9.9, 5.9), (x + over + 0.06, 5.9)]);
            set(&mut m, left, spaced(0.4));
            above(&mut m, (x, 0.0), (x + over, 6.0));
            let joists: Vec<Member> = floor(&m, 1).into_iter().filter(|x| x.key.role == Joist).collect();
            wrong.extend(overlaps(&format!("{x:.2} {over}"), &joists));
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

/// A wall on the edge of a room of its own way stands on the double boards there, also when it is a little off the way of
/// the joists: no board that ends in a point is squeezed in beside those.
#[test]
fn a_wall_on_the_double_boards_at_the_edge_of_a_room_needs_no_more() {
    for over in [0.0, 0.06, 0.1, -0.1] {
        let mut m = plain();
        m.rooms.retain(|r| r.level == 0);
        let left = room(&mut m, 1, &[(0.1, 0.1), (2.94, 0.1), (2.94 + over, 5.9), (0.1, 5.9)]);
        room(&mut m, 1, &[(3.06, 0.1), (9.9, 0.1), (9.9, 5.9), (3.06 + over, 5.9)]);
        set(&mut m, left, turned_to(0.0));
        let before = joists(&m).len();
        above(&mut m, (3.0, 0.0), (3.0 + over, 6.0));
        assert_eq!(joists(&m).len(), before, "{over}");
        let list: Vec<Member> = floor(&m, 1).into_iter().filter(|x| x.key.role == Joist).collect();
        assert_eq!(overlaps(&format!("{over}"), &list), Vec::<String>::new());
    }
}

/// In a room with joists of its own way those count: a wall across the others can run along them.
#[test]
fn rooms_with_joists_of_their_own() {
    let mut m = plain();
    m.rooms.retain(|r| r.level == 0);
    above(&mut m, (5.0, 0.0), (5.0, 6.0));
    let left = room(&mut m, 1, &rect(0.1, 0.1, 4.95, 5.9));
    room(&mut m, 1, &rect(5.05, 0.1, 9.9, 5.9));
    above(&mut m, (1.0, 3.1), (4.95, 3.1));
    let along_x = |m: &ArchModel| {
        let list = floor(m, 1);
        of(&list, Joist).iter().filter(|x| x.board.along.x.abs() > 0.9 && (crate::poly::centre(&x.board.ring).y - 3.1).abs() < 0.07).count()
    };
    assert_eq!(along_x(&m), 0);
    set(&mut m, left, turned_to(0.0));
    assert_eq!(along_x(&m), 2);
    sound("own way", &m);
    // At their own distance too, and the wall at the edge of the room stands on the double boards there.
    set(&mut m, left, spaced(0.3));
    assert_eq!(along_x(&m), 0);
    sound("own distance", &m);
}

/// Studs that come up through the floor stand on none of it. Longer than any joist is said once, as before.
#[test]
fn walls_whose_studs_come_from_below_need_none() {
    let mut m = with(&[((3.0, 0.0), (3.0, 6.0))]);
    let id = inside(&mut m, (3.0, 0.0), (3.0, 6.0));
    m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.framing = Some(Box::new(WallFraming { balloon: Some(true), ..Default::default() })));
    let near = joists(&m).into_iter().filter(|j| (j.0 - 3.0).abs() < 0.06).count();
    assert!(near == 0 && longest(&m, 1) > 5.8, "{near}");
    assert_eq!(overlaps("studs through the floor", &members(&m)), Vec::<String>::new());
    // Blocking between the joists goes up to both of them.
    let mut m = with(&[((3.0, 0.0), (3.0, 6.0))]);
    let id = m.rooms.iter().find(|r| r.level == 1).expect("a room").id;
    let plain = count(&m, 1, Blocking);
    set(&mut m, id, RoomFraming { blocking: Some(true), ..Default::default() });
    assert!(plain == 0 && count(&m, 1, Blocking) >= 24, "{}", count(&m, 1, Blocking));
    sound("blocking", &m);
}

/// A frame that is made from the one before, after walls on the floor came, moved and went, is the one made anew: over
/// walls below, and on a floor with nothing under it.
#[test]
fn walls_that_come_and_go_leave_the_frame_that_is_made_anew() {
    let mut one = cottage();
    one.rooms.iter_mut().for_each(|r| r.framing = None);
    for (name, m, level) in [("upstairs", plain(), 1), ("downstairs", one, 0)] {
        let mut frame = HouseFrame::make(&m, None);
        let mut m = m;
        for (k, x) in [3.0, 3.0, 4.1, 4.3, 2.2].into_iter().enumerate() {
            match k {
                1 | 3 => m.walls.last_mut().into_iter().for_each(|w| (w.start.x, w.end.x) = (x + 0.2, x + 0.2)),
                4 => drop(m.walls.pop()),
                _ => {
                    let id = inside(&mut m, (x, 0.2), (x, 5.8));
                    m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| (w.base_level, w.height) = (level, 2.4));
                }
            }
            frame = HouseFrame::make(&m, Some(frame));
            assert!(frame.members().eq(HouseFrame::make(&m, None).members()), "{name} {k}");
        }
    }
}

/// Only a wall along the joists makes the floor under it anew.
#[test]
fn a_wall_across_the_joists_changes_nothing_in_the_floor() {
    let mut m = with(&[((0.0, 3.0), (10.0, 3.0)), ((3.0, 0.0), (3.0, 3.0))]);
    let first = HouseFrame::make(&m, None);
    let id = m.rooms.iter().find(|r| r.level == 1).expect("a room").id;
    let same = |a: &HouseFrame, b: &HouseFrame| a.floor(id).zip(b.floor(id)).is_some_and(|(a, b)| std::ptr::eq(a.as_ptr(), b.as_ptr()));
    let across = m.walls.len() - 2;
    (m.walls[across].start.y, m.walls[across].end.y) = (3.2, 3.2);
    let next = HouseFrame::make(&m, Some(first.clone()));
    assert!(same(&first, &next));
    (m.walls[across + 1].start.x, m.walls[across + 1].end.x) = (3.3, 3.3);
    let last = HouseFrame::make(&m, Some(next.clone()));
    assert!(!same(&next, &last) && last.members().eq(HouseFrame::make(&m, None).members()));
}

/// A railing is no wall to carry.
#[test]
fn a_railing_stands_on_the_joists_of_the_layout() {
    let mut m = with(&[((3.0, 0.0), (3.0, 6.0))]);
    assert_eq!(doubles(&m).len(), 1);
    m.walls.last_mut().unwrap().wall_type = "Railing".into();
    assert!(doubles(&m).is_empty());
    assert_eq!(joists(&m), joists(&plain()));
}
