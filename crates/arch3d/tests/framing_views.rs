//! Views that show the frame of the house: sections, elevations and the drawing of one wall.
#![allow(clippy::unwrap_used)]

use cadcraft_arch::frame::HouseFrame;
use cadcraft_arch::plan::framing::NOTICE;
use cadcraft_arch::plan::place::text_width;
use cadcraft_arch3d::views::refresh;
use cadcraft_doc::arch::{
    ArchId, ArchKind, ArchModel, ArchView, FrameSettings, Level, Opening, OpeningKind, Room, RoomType, ViewGeometry, ViewKind, Wall,
};
use cadcraft_geom::Vec2;

/// 8 x 6 with a garage door and two windows in front, a door inside, and a floor.
fn house() -> ArchModel {
    let mut m = ArchModel::default();
    m.levels = vec![Level { index: 0, elevation: 0.0, ..Default::default() }];
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 6.0), (0.0, 6.0)].map(|(x, y)| Vec2::new(x, y));
    let mut front = ArchId(0);
    for k in 0..4 {
        let id = m.push_wall(Wall { exterior: true, height: 2.7, ..Wall::new(c[k], c[(k + 1) % 4], 0.2) });
        if k == 0 {
            front = id;
        }
    }
    let one = |offset, width, height, sill, kind| Opening { host: front, offset, width, height, sill, kind, ..Default::default() };
    m.push_opening(one(2.6, 4.0, 2.1, 0.0, OpeningKind::GarageDoor));
    m.push_opening(one(6.2, 0.6, 0.6, 1.4, OpeningKind::Window));
    m.push_opening(one(8.4, 1.8, 1.2, 0.9, OpeningKind::Window));
    let polygon = [(0.1, 0.1), (9.9, 0.1), (9.9, 5.9), (0.1, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.push_room(Room { polygon, room_type: RoomType::Living, ..Default::default() });
    m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
    m
}

fn view(framing: bool) -> ArchView {
    ArchView { name: "V".into(), look: [0.0, 1.0], framing, dimensions: true, ..Default::default() }
}

fn section(framing: bool, x: f64) -> ArchView {
    ArchView { kind: ViewKind::Section, look: [1.0, 0.0], cut: Some([[x, 9.0], [x, -3.0]]), layer: "A-SECT".into(), ..view(framing) }
}

fn made(m: &mut ArchModel, v: ArchView) -> ViewGeometry {
    m.views = vec![v];
    refresh(m, 1);
    let g = m.views[0].generated.clone().unwrap();
    assert_eq!(g.error, None);
    g
}

#[test]
fn a_view_without_framing_shows_the_finish_whatever_the_switch_says() {
    for v in [view(false), section(false, 8.4)] {
        let mut m = house();
        let framed = made(&mut m, v.clone());
        m.frame.as_mut().unwrap().whole = true;
        assert_eq!(made(&mut m, v.clone()), framed, "shown in 3D");
        m.frame = None;
        assert_eq!(made(&mut m, v), framed, "none at all");
    }
}

#[test]
fn a_section_has_the_finish_as_an_outline_and_the_cut_members_inside_it() {
    let mut m = house();
    let plain = made(&mut m, section(false, 8.4));
    let g = made(&mut m, section(true, 8.4));
    assert_eq!(g.extent, plain.extent);
    let (members, finish): (Vec<_>, Vec<_>) = g.rings.iter().partition(|r| r.material.starts_with("frame-"));
    // The same finish but for the piece that closes the wall over the window, and only what has no frame is still filled.
    assert_eq!(finish.len(), plain.rings.len() - 1);
    assert!(finish.iter().any(|r| r.kind == ArchKind::Wall) && finish.iter().filter(|r| r.kind == ArchKind::Wall).all(|r| r.hollow));
    // Plates and headers of the walls and joists of the floor, each a real section within what is cut there.
    let part = |name: &str| members.iter().filter(|r| r.material == format!("frame-{name}")).count();
    assert!(part("plate") >= 6 && part("header") == 2 && part("sill") == 1, "{} {} {}", part("plate"), part("header"), part("sill"));
    let bounds =
        |points: &[[f64; 2]], k: usize| points.iter().map(|p| p[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let walls: Vec<_> = finish.iter().filter(|f| f.kind == ArchKind::Wall).collect();
    let top = walls.iter().map(|f| bounds(&f.points, 1).1).fold(0.0, f64::max);
    for r in members.iter().filter(|r| r.kind == ArchKind::Wall) {
        // A header may reach into the gap the finish leaves round a window, never out of the wall's faces.
        let (u, v) = (bounds(&r.points, 0), bounds(&r.points, 1));
        let within = |f: &&cadcraft_doc::arch::ViewRing| bounds(&f.points, 0).0 < u.0 + 1e-3 && bounds(&f.points, 0).1 > u.1 - 1e-3;
        assert!(r.hollow && walls.iter().any(|f| within(*f)) && v.0 > -1e-3 && v.1 < top + 1e-3, "{}: {:?}", r.material, r.points);
    }
    // A stud just beyond the cut stands between the plates of the back wall.
    let back = |l: &&cadcraft_doc::arch::ViewLine| (l.a[0] - l.b[0]).abs() < 1e-6 && (l.b[1] - l.a[1]).abs() > 2.0 && l.kind == ArchKind::Wall;
    assert!(g.lines.iter().filter(back).count() > plain.lines.iter().filter(back).count());
}

#[test]
fn an_elevation_with_framing_shows_the_frame_in_place_of_the_finish() {
    let mut m = house();
    let plain = made(&mut m, view(false));
    let g = made(&mut m, view(true));
    assert!(g.lines.len() > plain.lines.len() + 40, "{} {}", g.lines.len(), plain.lines.len());
    assert!(!m.frame.as_ref().unwrap().whole, "the drawing itself is left as it is");
    m.frame.as_mut().unwrap().enabled = false;
    assert_eq!(made(&mut m, view(true)).lines, plain.lines);
}

fn wall_view(wall: u32, look: [f64; 2], scale: f64) -> ArchView {
    ArchView { wall: Some(ArchId(wall)), look, scale, ..view(true) }
}

/// The box of each text.
fn boxes(g: &ViewGeometry) -> Vec<(String, [f64; 4])> {
    let one = |l: &cadcraft_doc::arch::ViewLabel| {
        let (w, h) = (text_width(&l.text, l.height) / 2.0, l.height / 2.0);
        let (x, y) = if l.rotation == 0.0 { (w, h) } else { (h, w) };
        (l.text.clone(), [l.at[0] - x, l.at[1] - y, l.at[0] + x, l.at[1] + y])
    };
    g.labels.iter().map(one).collect()
}

#[test]
fn the_drawing_of_a_wall_has_its_sizes_and_the_place_of_every_stud_apart_from_one_another() {
    for (wall, look, scale) in [(0, [0.0, 1.0], 50.0), (0, [0.0, -1.0], 50.0), (0, [0.0, 1.0], 100.0), (1, [-1.0, 0.0], 25.0)] {
        let mut m = house();
        let g = made(&mut m, wall_view(wall, look, scale));
        let boxes = boxes(&g);
        for (i, (text, a)) in boxes.iter().enumerate() {
            let apart = |b: &[f64; 4]| a[2] < b[0] + 1e-9 || b[2] < a[0] + 1e-9 || a[3] < b[1] + 1e-9 || b[3] < a[1] + 1e-9;
            for (other, b) in &boxes[i + 1..] {
                assert!(apart(b), "{wall} at 1:{scale}: {text} is printed over {other}");
            }
            for l in g.lines.iter().chain(&g.indicators) {
                // The marks slant and the pieces do not: a line through a text has a point well inside it.
                let through = (0..=40).map(|k| f64::from(k) / 40.0).any(|t| {
                    let p = [l.a[0] + (l.b[0] - l.a[0]) * t, l.a[1] + (l.b[1] - l.a[1]) * t];
                    p[0] > a[0] + 1e-3 && p[0] < a[2] - 1e-3 && p[1] > a[1] + 1e-3 && p[1] < a[3] - 1e-3
                });
                assert!(!through, "{wall} at 1:{scale}: a line runs through {text}");
            }
            assert!(a[0] > g.extent[0] - 1e-6 && a[1] > g.extent[1] - 1e-6 && a[2] < g.extent[2] + 1e-6 && a[3] < g.extent[3] + 1e-6);
        }
        assert!(boxes.iter().any(|b| b.0 == NOTICE));
        assert!(g.labels.iter().all(|l| l.height >= 0.0018 * scale), "1.8 mm on paper and more");
        // One number for each stud on the foot plate, from the left end, rising.
        let house = HouseFrame::make(&m, None);
        let on_plate = house.wall(ArchId(wall)).unwrap().iter().filter(|x| x.board.along == Vec2::ZERO && x.board.z.0 < 0.1).count();
        let numbers: Vec<f64> = g.labels.iter().filter(|l| l.rotation != 0.0).filter_map(|l| l.text.parse().ok()).collect();
        assert_eq!(numbers.len(), on_plate);
        assert!(numbers.iter().all(|n| *n > 0.0 && *n < 10_200.0));
    }
}

#[test]
fn the_drawing_of_a_wall_says_what_is_over_and_round_each_opening() {
    let mut m = house();
    let g = made(&mut m, wall_view(0, [0.0, 1.0], 50.0));
    let has = |g: &ViewGeometry, text: &str| g.labels.iter().any(|l| l.text.contains(text));
    for text in ["Studs 2x6 @ 406", "Plates 2x6: 1 below, 2 above", "(3) LVL 1-3/4x11-7/8", "(2) 2x10", "hole 1880 x ", " up"] {
        assert!(has(&g, text), "{text} in {:?}", g.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
    }
    // A dimension lies level, and a wall with few studs of full height still says how far apart they are.
    assert!(g.dims.iter().any(|d| d.a[1] == d.b[1]) && g.dims.len() == 2);
    m.walls[0].end = Vec2::new(4.8, 0.0);
    m.openings.truncate(1);
    m.openings[0].offset = 2.4;
    assert!(has(&made(&mut m, wall_view(0, [0.0, 1.0], 50.0)), "Studs 2x6 @ 406"));
    let mut m = house();
    // It follows the wall and its openings, and says why there is nothing to draw.
    m.openings[2].width = 1.0;
    assert!(!has(&made(&mut m, wall_view(0, [0.0, 1.0], 50.0)), "hole 1880 x "));
    m.walls[0].cast = Some(Default::default());
    m.views = vec![wall_view(0, [0.0, 1.0], 50.0), wall_view(9, [0.0, 1.0], 50.0)];
    refresh(&mut m, 2);
    let error = |k: usize| m.views[k].generated.as_ref().unwrap().error.clone().unwrap();
    assert!(error(0).contains("w0 has no studs: cast") && error(1).contains("gone"), "{} {}", error(0), error(1));
}

#[test]
fn hostile_views_and_walls_never_give_a_number_that_is_none() {
    let mut m = house();
    m.walls[2].end = Vec2::new(f64::NAN, 1.0);
    for v in [
        ArchView { scale: f64::NAN, ..wall_view(0, [0.0, 1.0], 50.0) },
        ArchView { look: [f64::NAN, 0.0], ..wall_view(0, [0.0, 1.0], 50.0) },
        wall_view(2, [0.0, 1.0], 50.0),
        ArchView { depth: Some(-1.0), ..section(true, 8.4) },
        ArchView { scope: Some([[5.0, 5.0], [5.1, 5.1]]), ..section(true, 5.0) },
    ] {
        m.views = vec![v];
        refresh(&mut m, 3);
        let g = m.views[0].generated.as_ref().unwrap();
        assert!(g.lines.iter().all(|l| l.a.iter().chain(&l.b).all(|v| v.is_finite())) && g.labels.iter().all(|l| l.at.iter().all(|v| v.is_finite())));
    }
}
