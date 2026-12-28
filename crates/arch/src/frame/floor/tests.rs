//! What must hold for the frames of floors, on houses with every kind of support, hole and outline.

use cadcraft_doc::ArchModel;
use cadcraft_doc::arch::{
    ArchId, Beam, CONCRETE_WALL_TYPE, Foundation, FoundationKind, FrameSettings, Level, LumberSize, LumberStandard, Opening, Room, RoomFraming,
    RoomType, Stair, Wall, WallFraming,
};
use cadcraft_geom::{Vec2, point_in_polygon};

use crate::drawn::every_way;
use crate::frame::wall_tests::{at, inside, of, round, square};
use crate::frame::{HouseFrame, Member, MemberRole};
use MemberRole::{Blocking, Header, Joist, Ledger, Plate, Rim, SillPlate, Trimmer};

mod cases;
mod garages;
mod under_walls;

/// The largest gap two pieces that touch have between them (m).
const TOUCH: f64 = 2e-3;

fn room(m: &mut ArchModel, level: u32, corners: &[(f64, f64)]) -> ArchId {
    m.push_room(Room { level, polygon: corners.iter().map(|(x, y)| at(*x, *y)).collect(), room_type: RoomType::Living, ..Default::default() })
}

fn rect(x: f64, y: f64, to_x: f64, to_y: f64) -> [(f64, f64); 4] {
    [(x, y), (to_x, y), (to_x, to_y), (x, to_y)]
}

fn stem(m: &mut ArchModel, level: u32) {
    m.foundations.push(Foundation { level, kind: FoundationKind::Stem, ..Default::default() });
}

/// One storey on a stem wall, 8 by 6 m.
fn cottage() -> ArchModel {
    let mut m = square();
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    room(&mut m, 0, &rect(0.1, 0.1, 7.9, 5.9));
    m
}

/// The outside walls of `m` once more on a level at `floor`, and a room between them.
fn storey(m: &mut ArchModel, name: &str, floor: f64, structure: f64) -> u32 {
    let level = m.levels.iter().map(|l| l.index + 1).max().unwrap_or(0);
    m.levels.push(Level { index: level, name: name.into(), elevation: floor, structure, ..Default::default() });
    let up: Vec<Wall> = m.walls.iter().filter(|w| w.exterior && w.base_level == 0).map(|w| Wall { base_level: level, ..w.clone() }).collect();
    let ring: Vec<Vec2> = up.iter().map(|w| w.start).collect();
    let polygon = crate::poly::offset_polygon(&ring, &vec![0.1; ring.len()], false).expect("a room");
    up.into_iter().for_each(|w| drop(m.push_wall(w)));
    m.push_room(Room { level, polygon, room_type: RoomType::Living, ..Default::default() });
    level
}

/// Two storeys, a wall 3 m from the front under the upper one, and stairs beside it.
fn two_storeys() -> ArchModel {
    let mut m = cottage();
    inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    let up = storey(&mut m, "Upper", 2.7, 0.3);
    let stair = m.push_stair(Stair { start: at(1.2, 3.7), from_level: 0, to_level: up, ..Default::default() });
    assert!(crate::stair_well::fit_well(&mut m, stair), "a stair with a well");
    m
}

/// A plan with a wing on a basement of concrete, a wall in the basement under the joint of the two.
fn wing() -> ArchModel {
    let mut m = round(&[(0.0, 0.0), (11.0, 0.0), (11.0, 5.0), (5.0, 5.0), (5.0, 9.0), (0.0, 9.0)]);
    m.levels =
        vec![Level { name: "Main".into(), ..Default::default() }, Level { index: 1, name: "Basement".into(), elevation: -2.7, ..Default::default() }];
    let down: Vec<Wall> = m.walls.iter().map(|w| Wall { base_level: 1, wall_type: CONCRETE_WALL_TYPE.into(), ..w.clone() }).collect();
    down.into_iter().for_each(|w| drop(m.push_wall(w)));
    let id = inside(&mut m, (0.0, 5.0), (5.0, 5.0));
    m.walls.iter_mut().filter(|w| w.id == id).for_each(|w| w.base_level = 1);
    room(&mut m, 0, &[(0.1, 0.1), (10.9, 0.1), (10.9, 4.9), (4.9, 4.9), (4.9, 8.9), (0.1, 8.9)]);
    m
}

/// Corners of 45 degrees and one of 60, over a storey with an inside wall across it.
fn askew() -> ArchModel {
    let mut m = round(&[(0.0, 0.0), (3.0, 0.0), (3.9, -0.9), (5.7, -0.9), (6.6, 0.0), (10.0, 0.0), (12.0, 3.4), (12.0, 7.0), (0.0, 7.0)]);
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    inside(&mut m, (0.0, 3.0), (12.0, 3.4));
    storey(&mut m, "Upper", 2.7, 0.3);
    m
}

/// An upper floor open over a part of the lower one, with a beam under it and a room framed the other way.
fn open_plan() -> ArchModel {
    let mut m = cottage();
    let up = storey(&mut m, "Upper", 2.7, 0.3);
    let id = room(&mut m, up, &rect(5.4, 2.2, 7.9, 5.9));
    m.rooms.iter_mut().filter(|r| r.id == id).for_each(|r| r.room_type = RoomType::OpenBelow);
    m.push_beam(Beam { start: at(0.2, 2.0), end: at(7.8, 2.0), bottom: Some(2.447 - 0.24), ..Default::default() });
    let bath = room(&mut m, up, &rect(0.1, 3.05, 2.95, 5.9));
    let turned = Some(Box::new(RoomFraming { joist_direction: Some(0.0), blocking: Some(true), ..Default::default() }));
    m.rooms.iter_mut().filter(|r| r.id == bath).for_each(|r| r.framing = turned.clone());
    m
}

/// `m` turned by `degrees` and moved off the origin.
fn turned(m: &ArchModel, degrees: f64) -> ArchModel {
    let mut m = m.clone();
    let way = Vec2::from_angle(degrees.to_radians());
    let to = |p: Vec2| way * p.x + way.perp() * p.y + at(31.7, -12.3);
    m.walls.iter_mut().for_each(|w| (w.start, w.end) = (to(w.start), to(w.end)));
    m.beams.iter_mut().for_each(|b| (b.start, b.end) = (to(b.start), to(b.end)));
    for r in &mut m.rooms {
        r.polygon.iter_mut().chain(r.holes.iter_mut().flatten()).for_each(|p| *p = to(*p));
        if let Some(d) = r.framing.as_mut().and_then(|f| f.joist_direction.as_mut()) {
            *d += degrees;
        }
    }
    m.stairs.iter_mut().for_each(|s| s.well.iter_mut().for_each(|p| *p = to(*p)));
    m
}

fn houses() -> Vec<(String, ArchModel)> {
    let mut out: Vec<(String, ArchModel)> = Vec::new();
    for (name, m) in [("cottage", cottage()), ("two storeys", two_storeys()), ("wing", wing()), ("askew", askew()), ("open plan", open_plan())] {
        let metric = ArchModel { frame: Some(FrameSettings { enabled: true, standard: LumberStandard::Metric, ..Default::default() }), ..m.clone() };
        out.push((format!("{name}, metric"), metric));
        out.push((format!("{name}, turned"), turned(&m, 17.0)));
        out.push((name.into(), m));
    }
    out
}

fn floors(m: &ArchModel) -> Vec<Member> {
    let frame = HouseFrame::make(m, None);
    let levels = m.levels.iter().filter_map(|l| frame.loose_floor(l.index));
    m.rooms.iter().filter_map(|r| frame.floor(r.id)).chain(levels).flat_map(|f| f.iter().cloned()).collect()
}

/// The members of the floor of the level `level`.
fn floor(m: &ArchModel, level: u32) -> Vec<Member> {
    let frame = HouseFrame::make(m, None);
    m.rooms.iter().filter(|r| r.level == level).filter_map(|r| frame.floor(r.id)).flat_map(|f| f.iter().cloned()).collect()
}

fn z_of(x: &Member) -> (f64, f64) {
    x.board.z
}

/// How deep the rings `a` and `b` lie in one another, both convex; below zero the distance between them.
fn depth(a: &[Vec2], b: &[Vec2]) -> f64 {
    let sides = |r: &[Vec2]| super::area::sides(r).map(|(p, q)| (q - p).normalized()).collect::<Vec<_>>();
    let extent = crate::panelling::extent;
    let over = |d: Vec2| {
        let ((p, q), (r, s)) = (extent(a, d.perp()), extent(b, d.perp()));
        q.min(s) - p.max(r)
    };
    sides(a).into_iter().chain(sides(b)).map(over).fold(f64::INFINITY, f64::min)
}

fn overlaps(name: &str, all: &[Member]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, a) in all.iter().enumerate() {
        for b in &all[i + 1..] {
            let high = z_of(a).1.min(z_of(b).1) - z_of(a).0.max(z_of(b).0);
            if a.board.tilt.is_some() || b.board.tilt.is_some() || high <= 1e-3 {
                continue;
            }
            let deep = depth(&a.board.ring, &b.board.ring);
            if deep > 1e-3 {
                out.push(format!("{name}: {} is {deep:.3} in {}", a.key, b.key));
            }
        }
    }
    out
}

/// The ends of `x` in plan: a small square at each.
fn ends(x: &Member) -> [Vec<Vec2>; 2] {
    let (d, r) = (x.board.along, &x.board.ring);
    let ((u, v), (s, t)) = (crate::panelling::extent(r, d), crate::panelling::extent(r, d.perp()));
    let cut = |a: f64, b: f64| [(a, s), (b, s), (b, t), (a, t)].map(|(u, s)| d * u + d.perp() * s).to_vec();
    [cut(u - TOUCH, u + 0.02), cut(v - 0.02, v + TOUCH)]
}

/// The pieces of the floors with an end that touches nothing: neither a piece beside it nor one under it.
fn loose(name: &str, m: &ArchModel) -> Vec<String> {
    let frame = HouseFrame::make(m, None);
    let all: Vec<Member> = frame.members().cloned().collect();
    let mut out = Vec::new();
    // A ledger is fixed to the face of its wall.
    for x in floors(m).iter().filter(|x| !matches!(x.key.role, SillPlate | Ledger)) {
        for (n, end) in ends(x).iter().enumerate() {
            let touches = |o: &Member| {
                let (a, b) = (z_of(x), z_of(o));
                let beside = a.1.min(b.1) - a.0.max(b.0) > 0.01;
                let under = (b.1 - a.0).abs() < TOUCH;
                o.key != x.key && (beside || under) && depth(end, &o.board.ring) > if under { 0.01 } else { 0.0 }
            };
            let on_a_beam = |b: &Beam| {
                let level = m.level(b.level).map_or(0.0, |l| l.elevation);
                let (foot, top) = (level + m.beam_bottom(b), level + m.beam_bottom(b) + b.depth);
                depth(end, &b.outline()) > 0.0 && z_of(x).0 < top + TOUCH && z_of(x).1 > foot
            };
            if !all.iter().any(touches) && !m.beams.iter().any(on_a_beam) {
                let to = crate::poly::centre(end);
                out.push(format!("{name}: the end {n} of {} at {:.3}, {:.3} touches nothing", x.key, to.x, to.y));
            }
        }
    }
    out
}

#[test]
fn nothing_overlaps_and_nothing_floats() {
    let mut found = Vec::new();
    for (name, m) in houses() {
        let all: Vec<Member> = HouseFrame::make(&m, None).members().cloned().collect();
        assert!(of(&all, Joist).len() > 8 && of(&all, Rim).len() >= 4, "{name}: {}", all.len());
        found.extend(overlaps(&name, &all).into_iter().take(6));
        found.extend(loose(&name, &m).into_iter().take(6));
    }
    assert!(found.is_empty(), "{} faults: {found:#?}", found.len());
}

#[test]
fn no_member_stands_in_a_hole_or_outside_its_floor() {
    for (name, m) in houses() {
        for l in &m.levels {
            let holes = super::input::holes(&m, l.index).0;
            let outline = super::outlines(&m, l.index, &crate::roof::outer_footprints(&m, l.index));
            for x in floor(&m, l.index) {
                for h in &holes {
                    assert!(depth(&x.board.ring, h) <= 1e-3 || h.len() > 4, "{name}: {} stands in a hole", x.key);
                    assert!(!point_in_polygon(h, crate::poly::centre(&x.board.ring)), "{name}: {} lies in a hole", x.key);
                }
                let within = |p: &Vec2| outline.iter().any(|f| point_in_polygon(&f.outer, *p));
                assert!(x.board.ring.iter().all(within), "{name}: {} reaches out of the house", x.key);
            }
        }
    }
}

#[test]
fn every_joist_has_a_real_size() {
    for (name, m) in houses() {
        let frame = HouseFrame::make(&m, None);
        for x in floors(&m) {
            let across = crate::panelling::extent(&x.board.ring, x.board.along.perp());
            let mut measured = [across.1 - across.0, z_of(&x).1 - z_of(&x).0];
            let mut size = [x.size.width, x.size.depth];
            measured.sort_by(f64::total_cmp);
            size.sort_by(f64::total_cmp);
            assert!(measured.iter().zip(size).all(|(a, b)| (a - b).abs() < 1e-6), "{name}: {} {measured:?} {size:?}", x.key);
            assert!(x.size.name.is_some() && x.length > 0.04, "{name}: {}", x.key);
        }
        assert!(m.levels.iter().filter_map(|l| frame.joists(l.index)).all(|j| j.size.name.is_some() && j.z.1 > j.z.0));
    }
}

/// The heights of the trial: on a stem wall, on framed walls, on concrete.
#[test]
fn floors_lie_as_high_as_what_is_under_them_and_the_walls_end_at_their_joists() {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
    // A floor 0.3 thick on a stem wall: 2x10 on one plate, 9 mm of shims under it.
    let m = cottage();
    let frame = HouseFrame::make(&m, None);
    let j = frame.joists(0).expect("joists");
    assert!(j.size.to_string() == "2x10" && near(j.z.0, -0.253) && near(j.z.1, -0.018), "{j:?}");
    let sills: Vec<Member> = floor(&m, 0).into_iter().filter(|x| x.key.role == SillPlate).collect();
    assert_eq!(sills.len(), 4);
    assert!(sills.iter().all(|x| near(z_of(x).0, -0.291) && near(z_of(x).1, -0.253) && x.size.to_string() == "2x6"));
    // The plates of the wall stand on the boards of the floor.
    let foot = |frame: &HouseFrame, w: usize| frame.wall(m.walls[w].id).expect("framed").iter().map(|x| z_of(x).0).fold(9.0, f64::min);
    assert!(near(foot(&frame, 0), 0.0));
    for (structure, floor_at, size, under) in [(0.3, 2.7, "2x10", 2.447), (0.35, 3.05, "2x12", 2.746), (0.253, 2.7, "2x10", 2.447)] {
        let mut m = cottage();
        m.levels[0].ceiling_height = floor_at - structure;
        inside(&mut m, (0.0, 3.0), (8.0, 3.0));
        storey(&mut m, "Upper", floor_at, structure);
        for height in [floor_at - structure, floor_at, floor_at + 0.2] {
            m.walls.iter_mut().filter(|w| w.base_level == 0).for_each(|w| w.height = height);
            let frame = HouseFrame::make(&m, None);
            let j = frame.joists(1).expect("joists");
            assert!(j.size.to_string() == size && near(j.z.0, under) && near(j.z.1, floor_at - 0.018), "{structure}: {j:?}");
            for w in m.walls.iter().filter(|w| w.base_level == 0) {
                let top = frame.wall(w.id).expect("framed").iter().map(|x| z_of(x).1).fold(0.0, f64::max);
                assert!(near(top, under), "{structure} {height}: w{} ends at {top}", w.id.0);
            }
        }
    }
    let m = wing();
    let frame = HouseFrame::make(&m, None);
    let cut = frame.cut(m.walls[6].id).expect("the concrete ends under the floor");
    assert!(near(cut.top, -0.291) && cut.level == 0 && frame.cut(m.walls[0].id).is_none(), "{cut:?}");
    assert!(frame.joists(1).is_none(), "the floor of the basement lies on the ground");
}

/// A sill plate lies whole on the concrete, and the rim stands over its outer edge.
#[test]
fn the_sill_lies_whole_on_the_stem_wall() {
    for (name, m) in [
        ("cottage", cottage()),
        ("thick walls", {
            let mut m = cottage();
            m.walls.iter_mut().for_each(|w| w.thickness = 0.25);
            m
        }),
    ] {
        let thick = m.walls[0].thickness;
        let list = floor(&m, 0);
        let along = of(&list, SillPlate).into_iter().chain(of(&list, Rim)).filter(|x| x.board.along.y.abs() < 0.5);
        let along: Vec<_> = along.collect();
        let front = |role| {
            let here = along.iter().filter(|x| x.key.role == role).map(|x| crate::panelling::extent(&x.board.ring, Vec2::Y));
            here.min_by(|a, b| a.0.total_cmp(&b.0))
        };
        let (sill, rim) = (front(SillPlate).expect("a sill"), front(Rim).expect("a rim"));
        let face = -thick / 2.0;
        assert!(sill.0 >= face && sill.1 <= face + 0.2 + 1e-9, "{name}: {sill:?}");
        assert!((sill.0 - rim.0).abs() < 1e-9, "{name}: {rim:?}");
    }
}

#[test]
fn joists_stand_on_their_layout_the_short_way() {
    let m = cottage();
    let list = floor(&m, 0);
    let mut xs: Vec<f64> = of(&list, Joist).iter().map(|x| crate::poly::centre(&x.board.ring).x).collect();
    xs.sort_by(f64::total_cmp);
    assert_eq!((xs.len(), of(&list, Rim).len()), (19, 4));
    assert!(xs.windows(2).all(|w| (w[1] - w[0] - 0.4064).abs() < 1e-9), "{xs:?}");
    assert!(of(&list, Joist).iter().all(|x| x.board.along == Vec2::Y && x.length > 5.9));
    // As asked: another distance, another size.
    let own = FrameSettings { enabled: true, joist: LumberSize::named("2x8"), joist_spacing: Some(0.3), ..Default::default() };
    let frame = HouseFrame::make(&ArchModel { frame: Some(own), ..m.clone() }, None);
    let j = frame.joists(0).expect("joists");
    assert_eq!((j.size.to_string().as_str(), j.spacing, j.direction), ("2x8", 0.3, 90.0));
    assert!(frame.members().filter(|x| x.key.role == Joist).count() > xs.len());
}

/// Over a wall in the middle the joists lap, and pieces stand between them; without need the wall carries nothing.
#[test]
fn joists_are_cut_over_a_wall_that_carries_them_and_lap() {
    let long = |m: &ArchModel| of(&floor(m, 1), Joist).iter().map(|x| x.length).fold(0.0, f64::max);
    let mut m = cottage();
    let wall = inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    storey(&mut m, "Upper", 2.7, 0.3);
    let bears = |m: &ArchModel| HouseFrame::make(m, None).bears(wall);
    // 5.8 m free is more than 16 feet.
    assert!(bears(&m) && long(&m) < 3.2, "{}", long(&m));
    let list = floor(&m, 1);
    let over: Vec<_> = of(&list, Joist).into_iter().filter(|x| crate::panelling::extent(&x.board.ring, Vec2::Y).1 < 4.0).collect();
    assert!(over.iter().all(|x| (crate::panelling::extent(&x.board.ring, Vec2::Y).1 - 3.0445).abs() < 1e-6), "up to the far side of the studs");
    assert!(of(&list, Blocking).len() >= 18);
    let say = |m: &mut ArchModel, bearing| {
        let own = Some(Box::new(WallFraming { bearing: Some(bearing), ..Default::default() }));
        m.walls.iter_mut().filter(|w| w.id == wall).for_each(|w| w.framing = own.clone());
    };
    say(&mut m, false);
    assert!(!bears(&m) && long(&m) > 5.8);
    // With the wall nearer to one side nothing runs too far, until somebody says that it carries them.
    let mut near = cottage();
    let wall = inside(&mut near, (0.0, 1.5), (8.0, 1.5));
    near.walls.iter_mut().filter(|w| w.exterior).for_each(|w| (w.start.y, w.end.y) = (w.start.y.min(4.8), w.end.y.min(4.8)));
    near.rooms[0].polygon.iter_mut().for_each(|p| p.y = p.y.min(4.7));
    storey(&mut near, "Upper", 2.7, 0.3);
    let bears = |m: &ArchModel| HouseFrame::make(m, None).bears(wall);
    assert!(!bears(&near) && long(&near) > 4.6);
    near.walls
        .iter_mut()
        .filter(|w| w.id == wall)
        .for_each(|w| w.framing = Some(Box::new(WallFraming { bearing: Some(true), ..Default::default() })));
    assert!(bears(&near) && long(&near) < 3.5);
}

#[test]
fn stairs_get_double_joists_beside_them_and_double_headers() {
    let m = two_storeys();
    let list = floor(&m, 1);
    let mut beside: Vec<i64> = of(&list, Trimmer).iter().map(|x| (crate::poly::centre(&x.board.ring).x * 1e3) as i64).collect();
    beside.sort();
    beside.dedup();
    assert_eq!((of(&list, Header).len(), beside.len()), (4, 4), "{:?}", list.iter().map(|x| x.key.to_string()).collect::<Vec<_>>());
    let open = open_plan();
    let list = floor(&open, 1);
    assert!(of(&list, Header).len() >= 4 && of(&list, Trimmer).len() >= 4);
}

#[test]
fn a_room_turns_its_own_joists_and_only_those() {
    let m = open_plan();
    let frame = HouseFrame::make(&m, None);
    let bath = m.rooms.last().expect("the last room").id;
    let own = frame.joists_under(bath).expect("framed");
    assert_eq!((own.direction, frame.joists(1).expect("framed").direction), (0.0, 90.0));
    let ways = |id| frame.floor(id).expect("framed").iter().filter(|x| x.key.role == Joist).map(|x| x.board.along).collect::<Vec<_>>();
    assert!(ways(bath).len() > 4 && ways(bath).iter().all(|d| *d == Vec2::X));
    assert!(ways(m.rooms[1].id).iter().all(|d| *d == Vec2::Y));
    // Between them pieces half way along, as asked for this room.
    assert!(frame.floor(bath).expect("framed").iter().filter(|x| x.key.role == Blocking).count() >= 4);
    // The same way as the others, it is no floor of its own.
    let mut same = m.clone();
    same.rooms.iter_mut().filter_map(|r| r.framing.as_mut()).for_each(|f| f.joist_direction = Some(270.0));
    assert!(of(&floor(&same, 1), Header).len() < of(&floor(&m, 1), Header).len());
}

#[test]
fn walls_drawn_either_way_give_the_same_floor() {
    let plain = |m: &ArchModel| {
        let mut all: Vec<String> = floors(m).iter().map(|x| format!("{} {:.4} {:.4} {:.4}", x.key, x.length, z_of(x).0, z_of(x).1)).collect();
        all.sort();
        all
    };
    for (name, m) in [("two storeys", two_storeys()), ("wing", wing()), ("askew", askew()), ("open plan", open_plan())] {
        let want = plain(&m);
        for (k, other) in every_way(&m).into_iter().enumerate() {
            let got = plain(&other);
            let odd: Vec<_> = got.iter().filter(|x| !want.contains(x)).chain(want.iter().filter(|x| !got.contains(x))).take(6).collect();
            assert!(odd.is_empty(), "{name} {k}: {odd:#?}");
        }
    }
}

#[test]
fn a_floor_on_nothing_is_framed_and_named() {
    let mut m = cottage();
    m.foundations.clear();
    let said = |m: &ArchModel| HouseFrame::make(m, None).floor_notes().map(|n| n.text.clone()).collect::<Vec<_>>();
    assert_eq!(said(&m), ["No foundation is drawn under Main. Its floor rests on nothing."]);
    assert!(of(&floor(&m, 0), Joist).len() > 10 && of(&floor(&m, 0), SillPlate).is_empty());
    assert!(said(&cottage()).is_empty(), "{:?}", said(&cottage()));
    // An upper storey that stands out past the lower one, by a little and by much.
    for (out, notes) in [(0.4, 0), (2.2, 1)] {
        let mut m = cottage();
        storey(&mut m, "Upper", 2.7, 0.3);
        for w in m.walls.iter_mut().filter(|w| w.base_level == 1) {
            (w.start.y, w.end.y) = (w.start.y + if w.start.y < 1.0 { -out } else { 0.0 }, w.end.y + if w.end.y < 1.0 { -out } else { 0.0 });
        }
        let found = said(&m);
        assert_eq!(found.len(), notes, "{out}: {found:?}");
        assert!(notes == 0 || found[0] == "w4 stands 2.20 m out past the wall below. A beam is needed.", "{found:?}");
        assert!(overlaps("overhang", &HouseFrame::make(&m, None).members().cloned().collect::<Vec<_>>()).is_empty());
    }
    // Too thin for a joist, and on the ground.
    let mut thin = cottage();
    thin.levels[0].structure = 0.12;
    assert_eq!(said(&thin), ["The floor of Main is too thin for joists."]);
    assert!(floors(&thin).is_empty());
    let mut slab = cottage();
    slab.foundations[0].kind = FoundationKind::Slab;
    assert!(floors(&slab).is_empty() && said(&slab).is_empty());
}

/// Joists end at a wall that goes on through their floor, on a ledger at the face of its studs.
#[test]
fn a_wall_through_two_storeys_carries_the_floor_on_a_ledger() {
    let mut m = cottage();
    let up = storey(&mut m, "Upper", 2.7, 0.3);
    m.walls.remove(4);
    m.walls[0].top_level = Some(up);
    let list = floor(&m, up);
    let ledger = of(&list, Ledger);
    assert_eq!(ledger.len(), 1);
    let (lo, _) = crate::panelling::extent(&ledger[0].board.ring, Vec2::Y);
    assert!((lo - (0.1 - 0.013)).abs() < 1e-9, "at the inner face of the studs: {lo}");
    let all: Vec<Member> = HouseFrame::make(&m, None).members().cloned().collect();
    assert_eq!(overlaps("through", &all), Vec::<String>::new());
}

#[test]
fn beams_carry_joists_from_under_them_or_between_them() {
    let with = |top: f64| {
        let mut m = cottage();
        storey(&mut m, "Upper", 2.7, 0.3);
        m.push_beam(Beam { start: at(0.2, 3.0), end: at(7.8, 3.0), bottom: Some(top - 0.24), ..Default::default() });
        m
    };
    let longest = |m: &ArchModel| of(&floor(m, 1), Joist).iter().map(|x| x.length).fold(0.0, f64::max);
    // Under the joists, a little lower with a plate on it, and between them.
    for (top, plates) in [(2.447, 0), (2.4, 1), (2.68, 0)] {
        let m = with(top);
        assert!(longest(&m) < 3.3, "{top}: {}", longest(&m));
        assert_eq!(of(&floor(&m, 1), SillPlate).len(), plates, "{top}");
        let beam = &m.beams[0];
        let (foot, head) = (top - 0.24, top);
        for x in floor(&m, 1) {
            let high = z_of(&x).1.min(head) - z_of(&x).0.max(foot);
            assert!(high <= 1e-3 || depth(&x.board.ring, &beam.outline()) <= 1e-3, "{top}: {} is in the beam", x.key);
        }
    }
    let low = with(2.3);
    assert!(longest(&low) > 5.8);
    let said: Vec<String> = HouseFrame::make(&low, None).floor_notes().map(|n| n.text.clone()).collect();
    assert_eq!(said, ["The top of bm0 is 0.15 m below the joists of Upper."]);
}

#[test]
fn a_lower_floor_hangs_in_the_one_round_it() {
    let mut m = two_storeys();
    let den = room(&mut m, 1, &rect(4.0, 0.1, 7.9, 2.9));
    m.rooms.iter_mut().filter(|r| r.id == den).for_each(|r| r.floor_height = Some(-0.15));
    let frame = HouseFrame::make(&m, None);
    let (own, level) = (frame.joists_under(den).expect("framed"), frame.joists(1).expect("framed"));
    assert!((level.z.1 - own.z.1 - 0.15).abs() < 1e-9);
    let all: Vec<Member> = frame.members().cloned().collect();
    assert_eq!(overlaps("den", &all), Vec::<String>::new());
    assert!(frame.floor_notes().any(|n| n.room == Some(den) && n.text.contains("0.15 m lower")));
}

#[test]
fn a_level_without_rooms_has_a_floor_too() {
    let mut m = cottage();
    m.rooms.clear();
    let frame = HouseFrame::make(&m, None);
    let list = frame.loose_floor(0).expect("framed");
    assert!(of(list, Joist).len() == 19 && list[0].key.to_string().starts_with("level0/"));
    assert!(frame.floor(ArchId(0)).is_none());
}

/// Joists that have their middle under one room and run on under the next one show when either is open.
#[test]
fn an_open_room_shows_the_joists_that_run_on_under_it() {
    let mut m = cottage();
    m.rooms.clear();
    let (front, back) = (room(&mut m, 0, &rect(0.1, 0.1, 7.9, 3.95)), room(&mut m, 0, &rect(0.1, 4.05, 7.9, 5.9)));
    let frame = HouseFrame::make(&m, None);
    let joists = |list: &[Member]| of(list, Joist).len();
    let of_room = |id| m.rooms.iter().find(|r| r.id == id).expect("a room");
    assert_eq!((joists(frame.floor(front).expect("framed")), joists(frame.floor(back).expect("framed"))), (19, 0));
    let shown = |id, open: &dyn Fn(ArchId) -> bool| joists(&frame.floor_under(&m, of_room(id), |r| open(r.id)).expect("framed"));
    assert_eq!((shown(front, &|_| true), shown(back, &|_| true)), (19, 0));
    assert_eq!((shown(front, &|id| id == front), shown(back, &|id| id == back)), (19, 19));
}

#[test]
fn only_a_floor_that_changed_is_laid_out_again() {
    let same = |a: &HouseFrame, b: &HouseFrame, id: ArchId| a.floor(id).zip(b.floor(id)).is_some_and(|(a, b)| std::ptr::eq(a.as_ptr(), b.as_ptr()));
    let mut m = two_storeys();
    let mut frame = HouseFrame::make(&m, None);
    let ids: Vec<ArchId> = vec![m.rooms[0].id, m.rooms[1].id];
    let mut step = |m: &ArchModel, kept: [bool; 2]| {
        let before = frame.clone();
        frame = HouseFrame::make(m, Some(before.clone()));
        assert!(frame.members().eq(HouseFrame::make(m, None).members()));
        assert_eq!([same(&before, &frame, ids[0]), same(&before, &frame, ids[1])], kept);
    };
    step(&m, [true, true]);
    // The inside wall carries the upper floor only.
    let inner = m.walls.iter().position(|w| !w.exterior).expect("an inside wall");
    (m.walls[inner].start.y, m.walls[inner].end.y) = (2.8, 2.8);
    step(&m, [true, false]);
    m.rooms[1].framing = Some(Box::new(RoomFraming { blocking: Some(true), ..Default::default() }));
    step(&m, [true, false]);
    m.foundations.clear();
    step(&m, [false, true]);
    m.stairs.clear();
    m.rooms.iter_mut().for_each(|r| r.holes.clear());
    m.rooms.retain(|r| r.room_type != RoomType::OpenBelow);
    step(&m, [true, false]);
}

#[test]
fn hostile_floors_never_panic() {
    let base = two_storeys();
    let huge = f64::MAX;
    let edits: Vec<Box<dyn Fn(&mut ArchModel)>> = vec![
        Box::new(|m| m.levels[1].elevation = f64::NAN),
        Box::new(|m| m.levels[1].structure = f64::INFINITY),
        Box::new(|m| m.levels[1].structure = -1.0),
        Box::new(|m| m.levels[1].structure = 1e300),
        Box::new(|m| m.rooms[1].polygon[0] = at(f64::NAN, 0.0)),
        Box::new(|m| m.rooms[1].polygon.swap(0, 1)),
        Box::new(|m| m.rooms[1].polygon.truncate(2)),
        Box::new(|m| m.rooms[1].framing = Some(Box::new(RoomFraming { joist_direction: Some(f64::NAN), ..Default::default() }))),
        Box::new(|m| {
            m.rooms[1].framing = Some(Box::new(RoomFraming { joist_direction: Some(1e300), joist_spacing: Some(0.1), ..Default::default() }))
        }),
        Box::new(move |m| m.rooms[1].floor_height = Some(huge)),
        Box::new(|m| m.stairs[0].well = vec![at(0.0, 0.0), at(5.0, 5.0), at(5.0, 0.0), at(0.0, 5.0)]),
        Box::new(|m| m.stairs[0].well = vec![at(-50.0, -50.0), at(50.0, -50.0), at(50.0, 50.0), at(-50.0, 50.0)]),
        Box::new(|m| m.stairs[0].well = vec![at(f64::INFINITY, 0.0); 4]),
        Box::new(|m| m.walls[0].start = at(1e9, 1e9)),
        Box::new(|m| m.walls.iter_mut().for_each(|w| (w.start, w.end) = (w.start * 1e5, w.end * 1e5))),
        Box::new(|m| m.walls.iter_mut().for_each(|w| (w.start, w.end) = (w.start * 1e-3, w.end * 1e-3))),
        Box::new(|m| m.beams.push(Beam { start: at(0.0, 0.0), end: at(0.0, 0.0), ..Default::default() })),
        Box::new(|m| m.beams.push(Beam { start: at(0.0, 0.0), end: at(f64::NAN, 0.0), ..Default::default() })),
        Box::new(|m| m.levels.push(m.levels[1].clone())),
        Box::new(|m| m.rooms.push(m.rooms[1].clone())),
        Box::new(|m| {
            m.frame = Some(FrameSettings { enabled: true, joist: Some(LumberSize::new(0.2, 0.2)), joist_spacing: Some(0.1), ..Default::default() })
        }),
        Box::new(|m| m.frame = Some(FrameSettings { enabled: true, joist_spacing: Some(5.0), ..Default::default() })),
    ];
    for (k, edit) in edits.iter().enumerate() {
        let mut m = base.clone();
        edit(&mut m);
        let frame = HouseFrame::make(&m, None);
        let sound = |x: &Member| x.board.ring.iter().all(|p| p.is_finite()) && x.board.z.0.is_finite() && x.board.z.1.is_finite();
        assert!(frame.members().all(sound), "{k}");
        assert!(frame.members().count() < 40_000, "{k}: {}", frame.members().count());
    }
    // Wide boards close together still stand beside one another.
    let mut m = cottage();
    m.frame = Some(FrameSettings { enabled: true, joist: Some(LumberSize::new(0.2, 0.2)), joist_spacing: Some(0.1), ..Default::default() });
    assert_eq!(overlaps("wide", &floors(&m)), Vec::<String>::new());
}

#[test]
fn a_plate_ends_at_the_joists_everywhere_a_floor_lies_and_nowhere_else() {
    // The upper storey covers a part of the lower one.
    let mut m = cottage();
    inside(&mut m, (0.0, 3.0), (8.0, 3.0));
    storey(&mut m, "Upper", 2.7, 0.3);
    for w in m.walls.iter_mut().filter(|w| w.base_level == 1) {
        (w.start.x, w.end.x) = (w.start.x.min(5.0), w.end.x.min(5.0));
    }
    m.rooms[1].polygon.iter_mut().for_each(|p| p.x = p.x.min(4.9));
    let frame = HouseFrame::make(&m, None);
    for k in [0, 4] {
        let tops: Vec<(f64, f64)> = of(frame.wall(m.walls[k].id).expect("framed"), Plate)
            .iter()
            .filter(|x| z_of(x).0 > 1.0)
            .map(|x| (crate::poly::centre(&x.board.ring).x, z_of(x).1))
            .collect();
        let highest = |pick: &dyn Fn(f64) -> bool| tops.iter().filter(|t| pick(t.0)).map(|t| t.1).fold(0.0, f64::max);
        assert!((highest(&|x| x < 5.0) - 2.447).abs() < 1e-6 && (highest(&|x| x > 5.0) - 2.7).abs() < 1e-6, "w{k}: {tops:?}");
    }
}

/// The studs of a wall run on through the floor when it is asked for: one frame for both storeys, the floor on a ledger.
#[test]
fn studs_run_on_through_the_floor_when_asked_to() {
    use crate::frame::wall_tests::{along, window};
    use MemberRole::Stud;
    let mut m = cottage();
    storey(&mut m, "Upper", 2.7, 0.3);
    m.walls[0].framing = Some(Box::new(WallFraming { balloon: Some(true), ..Default::default() }));
    m.push_opening(window(4, 2.0, 1.2));
    let check = |m: &ArchModel, offset: f64| {
        let frame = HouseFrame::make(m, None);
        let (lower, upper) = (frame.wall(m.walls[0].id).expect("framed"), frame.wall(m.walls[4].id).expect("framed with the other"));
        assert!(upper.is_empty() && frame.unframed(m, &m.walls[4]).is_none());
        assert!(of(lower, Stud).iter().any(|x| x.length > 5.0), "through both storeys");
        let sill = of(lower, MemberRole::Sill);
        assert!(sill.len() == 1 && z_of(sill[0]).1 > 3.5 && ((along(m, sill[0]).0.0 + along(m, sill[0]).0.1) / 2.0 - offset).abs() < 1e-6);
        assert!(frame.round(&m.openings[0]).is_some_and(|r| r.header.is_some()));
        let list = floor(m, 1);
        assert_eq!(of(&list, Ledger).len(), 1);
        let all: Vec<Member> = frame.members().cloned().collect();
        assert_eq!(overlaps("balloon", &all), Vec::<String>::new());
        assert_eq!(loose("balloon", m), Vec::<String>::new());
    };
    check(&m, 2.0);
    // The upper wall drawn from its other end.
    let w = &mut m.walls[4];
    std::mem::swap(&mut w.start, &mut w.end);
    m.openings[0].offset = 6.0;
    check(&m, 2.0);
    // Without a wall like it over it there is nothing to run through.
    m.walls[4].end.x = 5.0;
    let frame = HouseFrame::make(&m, None);
    assert!(frame.notes().any(|n| n.wall == m.walls[0].id && n.text.contains("do not run on")));
    assert!(!frame.wall(m.walls[4].id).expect("framed").is_empty());
}

/// A front in one line, of which the middle wall goes through both storeys: the floor hangs on a ledger there only.
#[test]
fn walls_in_one_line_are_looked_at_one_by_one() {
    let corners = [(0.0, 0.0), (3.0, 0.0), (6.0, 0.0), (10.0, 0.0), (10.0, 7.0), (0.0, 7.0)];
    let mut m = round(&corners);
    m.levels = vec![Level { name: "Main".into(), ..Default::default() }];
    stem(&mut m, 0);
    let up = storey(&mut m, "Upper", 2.7, 0.3);
    m.walls.remove(7);
    m.walls[1].top_level = Some(up);
    let list = floor(&m, up);
    let along = |x: &Member| crate::panelling::extent(&x.board.ring, Vec2::X);
    let ledger = of(&list, Ledger);
    assert_eq!(ledger.len(), 1);
    let (from, to) = along(ledger[0]);
    assert!((from - 3.0).abs() < 0.2 && (to - 6.0).abs() < 0.2, "{from} {to}");
    let front = of(&list, Rim).into_iter().filter(|x| x.board.along.y.abs() < 0.5 && crate::poly::centre(&x.board.ring).y < 0.5);
    assert_eq!(front.count(), 2);
    let all: Vec<Member> = HouseFrame::make(&m, None).members().cloned().collect();
    assert_eq!((overlaps("front", &all), loose("front", &m)), (vec![], vec![]));
    let said: Vec<String> = HouseFrame::make(&m, None).floor_notes().map(|n| n.text.clone()).collect();
    assert_eq!(said, ["Main", "Upper"].map(|l| format!("The joists under {l} run 7.0 m with nothing under them.")));
}

/// A hole in the middle of a room leaves joists beside it only: the room's floor has a frame all the same.
#[test]
fn a_room_with_a_hole_in_its_middle_has_joists() {
    let mut m = cottage();
    // The point that stands for the room lies in the hole.
    let hole = room(&mut m, 0, &rect(1.0, 0.1, 7.0, 5.0));
    let open = m.rooms.iter_mut().find(|r| r.id == hole).expect("a room");
    open.room_type = RoomType::OpenBelow;
    let hole = open.polygon.clone();
    let middle = cadcraft_geom::region::interior_point(&m.rooms[0].polygon).expect("a point");
    assert!(point_in_polygon(&hole, middle));
    let frame = HouseFrame::make(&m, None);
    assert!(frame.joists_under(m.rooms[0].id).is_some());
    assert!(of(frame.floor(m.rooms[0].id).expect("framed"), Joist).len() > 4);
}

#[test]
fn studs_past_the_concrete_and_openings_up_into_the_joists_are_named() {
    let mut m = cottage();
    m.walls.iter_mut().for_each(|w| w.thickness = 0.25);
    let said: Vec<String> = HouseFrame::make(&m, None).floor_notes().map(|n| n.text.clone()).collect();
    assert_eq!(said.iter().filter(|t| t.ends_with("stand 37 mm in past the concrete under it.")).count(), 4, "{said:?}");
    let mut m = cottage();
    storey(&mut m, "Upper", 2.7, 0.3);
    m.walls[0].cast = Some(Default::default());
    let opening = |sill: f64| Opening { host: m.walls[0].id, offset: 4.0, width: 1.0, height: 1.4, sill, ..Default::default() };
    for (sill, notes) in [(1.0, 0), (1.2, 1)] {
        let mut m = m.clone();
        m.push_opening(opening(sill));
        let frame = HouseFrame::make(&m, None);
        assert_eq!(frame.notes().filter(|n| n.opening == Some(m.openings[0].id) && n.text.contains("into the joists")).count(), notes, "{sill}");
    }
}
