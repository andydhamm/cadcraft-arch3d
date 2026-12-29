//! Views that show the frame of the house: sections, elevations and the drawing of one wall.
#![allow(clippy::unwrap_used)]

use cadcraft_arch::frame::HouseFrame;
use cadcraft_arch::plan::framing::NOTICE;
use cadcraft_arch::plan::place::text_width;
use cadcraft_arch3d::views::refresh;
use cadcraft_doc::arch::{
    ArchId, ArchKind, ArchModel, ArchView, FrameSettings, Level, LumberStandard, Opening, OpeningKind, Roof, RoofDirective, Room, RoomType,
    ViewGeometry, ViewKind, Wall,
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
    let g = m.views[0].generated.as_deref().cloned().unwrap();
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
    // As large, but for the line of text under it.
    let [x0, low, x1, y1] = plain.extent;
    assert!((g.extent[1] - low + 0.25).abs() < 1e-6 && [g.extent[0], g.extent[2], g.extent[3]] == [x0, x1, y1], "{:?}", g.extent);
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

/// Under the drawing, inside its box, and not in one of the finished house.
#[test]
fn a_view_with_framing_says_that_no_size_is_calculated() {
    let mut m = house();
    for (v, plain) in [(view(true), view(false)), (section(true, 2.0), section(false, 2.0))] {
        let g = made(&mut m, v);
        let said: Vec<_> = g.labels.iter().filter(|l| l.text == NOTICE).collect();
        assert_eq!(said.len(), 1);
        let low = g.lines.iter().flat_map(|l| [l.a[1], l.b[1]]).fold(f64::MAX, f64::min);
        assert!(said[0].at[1] + said[0].height / 2.0 < low && said[0].at[1] - said[0].height / 2.0 >= g.extent[1] - 1e-9);
        let bare = made(&mut m, plain);
        assert!(!bare.labels.iter().any(|l| l.text == NOTICE));
    }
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

/// 10 x 8, walls 2.4 high, under a gable roof with its ridge along x; the room under it is open to the roof.
fn under_a_gable() -> ArchModel {
    let mut m = ArchModel::default();
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for k in 0..4 {
        let roof_directive = if k % 2 == 1 { RoofDirective::Gable } else { RoofDirective::default() };
        m.push_wall(Wall { exterior: true, height: 2.4, roof_directive, ..Wall::new(c[k], c[(k + 1) % 4], 0.2) });
    }
    let polygon = [(0.1, 0.1), (9.9, 0.1), (9.9, 7.9), (0.1, 7.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.push_room(Room { polygon, flat_ceiling: false, room_type: RoomType::Living, ..Default::default() });
    let seed = Roof { pitch_rise: 8.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.2, ..Default::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap();
    m.push_roof(roof);
    m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
    m
}

#[test]
fn a_gable_wall_with_a_header_over_its_eaves_has_one_plate_below() {
    for (width, height, sill) in [(1.5, 1.2, 0.9), (1.8, 1.5, 0.7), (0.9, 0.9, 1.2)] {
        let mut m = under_a_gable();
        m.push_opening(Opening { host: ArchId(1), offset: 4.0, width, height, sill, kind: OpeningKind::Window, ..Default::default() });
        let g = made(&mut m, wall_view(1, [-1.0, 0.0], 50.0));
        let plates = g.labels.iter().find(|l| l.text.starts_with("Plates")).unwrap();
        assert_eq!(plates.text, "Plates 2x6: 1 below, 2 above", "a window {width} x {height}");
    }
}

#[test]
fn the_distance_of_the_studs_is_the_one_they_are_laid_out_at() {
    let mut told = 0;
    for spacing in [0.3048, 0.4064, 0.6] {
        for k in 0..120 {
            // Walls of 2.4 to 9 m with one to four windows, no two alike.
            let step = f64::from(k);
            let length = 2.4 + (step * 0.619) % 6.6;
            let mut m = ArchModel::default();
            let host = m.push_wall(Wall { exterior: true, height: 2.7, ..Wall::new(Vec2::ZERO, Vec2::new(length, 0.0), 0.2) });
            let mut at = 0.3 + (step * 0.137) % 0.4;
            for n in 0..=(k % 4) {
                let width = 0.6 + (step * 0.271 + f64::from(n) * 0.35) % 0.9;
                if at + width + 0.3 > length {
                    break;
                }
                let kind = OpeningKind::Window;
                m.push_opening(Opening { host, offset: at + width / 2.0, width, height: 1.2, sill: 0.9, kind, ..Default::default() });
                at += width + 0.2 + (step * 0.093) % 0.5;
            }
            let standard = LumberStandard::Metric;
            m.frame = Some(FrameSettings { enabled: true, standard, stud_spacing: Some(spacing), ..Default::default() });
            for look in [[0.0, 1.0], [0.0, -1.0]] {
                let g = made(&mut m, wall_view(0, look, 50.0));
                let studs = &g.labels.iter().find(|l| l.text.starts_with("Studs")).unwrap().text;
                if let Some((_, gap)) = studs.split_once(" @ ") {
                    assert_eq!(gap, format!("{:.0}", spacing * 1000.0), "a wall of {length} m with {} windows", m.openings.len());
                    told += 1;
                }
            }
        }
    }
    assert!(told > 700, "{told} of 720 drawings say it");
}

#[test]
fn a_rafter_behind_a_sloped_ceiling_breaks_no_line_of_the_room() {
    let mut m = under_a_gable();
    let cut = |framing| ArchView { look: [0.0, 1.0], cut: Some([[-3.0, 4.2], [13.0, 4.2]]), ..section(framing, 0.0) };
    let plain = made(&mut m, cut(false));
    let framed = made(&mut m, cut(true));
    let of = |g: &ViewGeometry, kind: ArchKind| g.lines.iter().filter(|l| l.kind == kind).cloned().collect::<Vec<_>>();
    // Where the slope of the ceiling meets the wall over there.
    let level = |g: &ViewGeometry| of(g, ArchKind::Wall).into_iter().chain(of(g, ArchKind::Room)).filter(|l| (l.a[1] - l.b[1]).abs() < 1e-6);
    let long: Vec<_> = level(&plain).filter(|l| (l.a[0] - l.b[0]).abs() > 9.0 && l.a[1] > 2.0 && l.a[1] < 2.6).collect();
    assert!(!long.is_empty(), "{:?}", level(&plain).collect::<Vec<_>>());
    for l in long {
        let same =
            |f: &cadcraft_doc::arch::ViewLine| (f.a[1] - l.a[1]).abs() < 1e-6 && ((f.a[0] - f.b[0]).abs() - (l.a[0] - l.b[0]).abs()).abs() < 1e-6;
        assert!(level(&framed).any(|f| same(&f)), "{l:?} is in pieces: {:?}", level(&framed).filter(|f| (f.a[1] - l.a[1]).abs() < 1e-6).count());
    }
    // No rafter shows in the room: they all lie over its ceiling. Cut ones show in the roof alone.
    let ceiling = |x: f64| x > 0.2 && x < 9.8;
    let stray = of(&framed, ArchKind::Roof).into_iter().filter(|l| ceiling(l.a[0]) && ceiling(l.b[0]) && l.a[1].max(l.b[1]) < 4.8).count();
    let before = of(&plain, ArchKind::Roof).into_iter().filter(|l| ceiling(l.a[0]) && ceiling(l.b[0]) && l.a[1].max(l.b[1]) < 4.8).count();
    assert_eq!(stray, before, "ends of rafters show through the ceiling or the wall");
}

#[test]
fn the_rafters_of_an_attic_show_over_the_flat_ceiling_under_it() {
    let mut m = under_a_gable();
    m.rooms[0].flat_ceiling = true;
    let cut = |framing| ArchView { look: [0.0, 1.0], cut: Some([[-3.0, 4.2], [13.0, 4.2]]), ..section(framing, 0.0) };
    // Nothing covers the underside of the roof there: each rafter over there is two long lines on it.
    let upright = |g: ViewGeometry| {
        let there = |l: &&cadcraft_doc::arch::ViewLine| l.a[0].min(l.b[0]) > 0.2 && l.a[0].max(l.b[0]) < 9.8 && (l.a[1] - l.b[1]).abs() > 1.0;
        g.lines.iter().filter(|l| l.kind == ArchKind::Roof).filter(there).count()
    };
    let (plain, framed) = (upright(made(&mut m, cut(false))), upright(made(&mut m, cut(true))));
    assert!(plain == 0 && framed > 20, "{plain} {framed}");
}

#[test]
fn the_drawing_of_a_deleted_wall_says_that_it_is_gone() {
    let mut m = house();
    let g = made(&mut m, wall_view(0, [0.0, 1.0], 50.0));
    assert!(g.lines.len() > 60);
    m.remove_walls(&[ArchId(0)]);
    refresh(&mut m, 2);
    let g = m.views[0].generated.as_ref().unwrap();
    assert_eq!(g.error.as_deref(), Some("w0 is gone: this was the drawing of its frame"));
    // Not an empty frame on the sheet: it says so there too.
    assert!(g.lines.is_empty() && g.labels.len() == 1 && g.labels[0].text == "w0 is gone: this was the drawing of its frame");
    assert!(g.extent[2] - g.extent[0] > 1.0 && g.extent[3] > g.extent[1]);
}

#[test]
fn every_opening_is_marked_or_found_by_its_place_and_the_numbers_stay_near_their_studs() {
    let mut m = house();
    m.walls[0].end = Vec2::new(14.0, 0.0);
    m.openings.clear();
    let one = |offset, width, height, sill| Opening { host: ArchId(0), offset, width, height, sill, kind: OpeningKind::Window, ..Default::default() };
    for o in [
        one(1.2, 0.6, 0.6, 1.5),
        one(2.0, 0.6, 0.6, 1.5),
        one(3.6, 1.8, 1.2, 0.9),
        one(5.6, 0.9, 2.05, 0.0),
        one(6.4, 0.35, 2.05, 0.0),
        one(10.0, 4.9, 2.13, 0.0),
        one(13.2, 0.5, 0.5, 1.6),
        one(12.8, 0.15, 0.15, 1.6),
    ] {
        m.push_opening(o);
    }
    for scale in [50.0, 100.0] {
        let g = made(&mut m, wall_view(0, [0.0, 1.0], scale));
        let notes: Vec<&str> = g.labels.iter().filter(|l| l.text.contains(": header")).map(|l| l.text.as_str()).collect();
        assert_eq!(notes.len(), 8);
        for note in &notes {
            let name = note.split([' ', ':']).next().unwrap();
            let named = notes.iter().filter(|n| n.split([' ', ':']).next() == Some(name) && !n.contains(" from the left")).count();
            assert_eq!(g.labels.iter().filter(|l| l.text == name).count(), named, "1:{scale}: {note}");
        }
        assert!(notes.iter().filter(|n| n.contains(" from the left")).count() <= 1, "1:{scale}: {notes:?}");
        // A line from a stud to its number is never flatter than one in four.
        for l in &g.indicators {
            let (across, down) = ((l.a[0] - l.b[0]).abs(), (l.a[1] - l.b[1]).abs());
            assert!(across < 4.0 * down + 1e-9, "1:{scale}: {across} m sideways, {down} m down");
        }
    }
}

#[test]
fn the_drawing_of_a_wall_gives_its_named_sizes_in_millimetres_once() {
    let mut m = house();
    let g = made(&mut m, wall_view(0, [0.0, 1.0], 50.0));
    let lines: Vec<&str> = g.labels.iter().filter(|l| l.text.contains(" = ")).map(|l| l.text.as_str()).collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    for size in ["2x6 = 38x140", "2x8 = 38x184", "2x10 = 38x235", "LVL 1-3/4x11-7/8 = 44x302"] {
        assert!(lines[0].contains(size), "{size} in {lines:?}");
    }
    m.frame.as_mut().unwrap().standard = LumberStandard::Metric;
    assert!(made(&mut m, wall_view(0, [0.0, 1.0], 50.0)).labels.iter().all(|l| !l.text.contains(" = ")), "their names say it");
}

/// Two storeys on a slab, the rooms of the upper one not found yet.
#[test]
fn the_floor_of_a_storey_without_rooms_is_no_room_of_the_storey_under_it() {
    let mut m = house();
    m.openings.clear();
    m.levels.push(Level { index: 1, elevation: 2.7, ..Default::default() });
    let up: Vec<Wall> = m.walls.iter().map(|w| Wall { base_level: 1, ..w.clone() }).collect();
    up.into_iter().for_each(|w| drop(m.push_wall(w)));
    // The second room has the number of the upper level.
    m.push_room(Room { polygon: m.rooms[0].polygon.iter().map(|p| *p + Vec2::new(0.0, 10.0)).collect(), ..m.rooms[0].clone() });
    m.foundations.push(cadcraft_doc::arch::Foundation { kind: cadcraft_doc::arch::FoundationKind::Slab, ..Default::default() });
    let g = made(&mut m, section(true, 5.0));
    let (members, finish): (Vec<_>, Vec<_>) = g.rings.iter().partition(|r| r.material.starts_with("frame-"));
    let slabs: Vec<_> = finish.iter().filter(|r| r.kind == ArchKind::Room && r.points.iter().all(|p| p[1] < 0.01)).collect();
    assert!(!slabs.is_empty() && slabs.iter().all(|r| !r.hollow), "concrete is filled: {slabs:?}");
    let floor: Vec<_> = members.iter().filter(|r| !matches!(r.kind, ArchKind::Wall)).collect();
    assert!(floor.len() >= 2 && floor.iter().all(|r| (r.kind, r.object) == (ArchKind::Level, ArchId(1))), "{floor:?}");
    // Nor in an elevation.
    let g = made(&mut m, view(true));
    assert!(g.lines.iter().any(|l| l.kind == ArchKind::Level) && !g.lines.iter().any(|l| l.kind == ArchKind::Room && l.a[1] > 2.0));
}

/// A house on a stem wall whose right part is a garage behind an inside wall at x = 6.
fn with_a_garage() -> ArchModel {
    let mut m = house();
    m.openings.truncate(1);
    m.openings[0].offset = 8.0;
    m.openings[0].width = 2.6;
    m.push_wall(Wall { exterior: false, height: 2.7, ..Wall::new(Vec2::new(6.0, 0.0), Vec2::new(6.0, 6.0), 0.12) });
    let ring = |x: f64, to: f64| [(x, 0.1), (to, 0.1), (to, 5.9), (x, 5.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.rooms[0].polygon = ring(0.1, 5.94);
    m.push_room(Room { polygon: ring(6.06, 9.9), room_type: RoomType::Garage, ..Default::default() });
    m.foundations.push(cadcraft_doc::arch::Foundation::default());
    m
}

/// The section through the house and its garage: joists and their rim on a stem wall up to the wall between the two, then
/// solid concrete out to the outer face of the garage's wall.
#[test]
fn a_section_through_a_garage_has_concrete_beside_the_joists() {
    let mut m = with_a_garage();
    // Across the cut.
    m.rooms[0].framing = Some(Box::new(cadcraft_doc::arch::RoomFraming { joist_direction: Some(90.0), ..Default::default() }));
    let along = |framing| ArchView { look: [0.0, 1.0], cut: Some([[-3.0, 3.0], [13.0, 3.0]]), ..section(framing, 0.0) };
    let g = made(&mut m, along(true));
    let span = |r: &cadcraft_doc::arch::ViewRing, k: usize| r.points.iter().map(|p| p[k]).fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
    let garage = m.rooms[1].id;
    let floor: Vec<_> = g.rings.iter().filter(|r| r.kind == ArchKind::Room && !r.material.starts_with("ceiling")).collect();
    let concrete: Vec<_> = floor.iter().filter(|r| r.object == garage).collect();
    assert!(concrete.len() >= 2 && concrete.iter().all(|r| !r.hollow && !r.material.starts_with("frame-")), "{concrete:?}");
    // The slab, and what of it lies under the outside wall.
    let from = concrete.iter().map(|r| span(r, 0).0).fold(f64::MAX, f64::min);
    let to = concrete.iter().map(|r| span(r, 0).1).fold(f64::MIN, f64::max);
    assert!(concrete.iter().all(|r| (span(r, 1).0 + 0.3).abs() < 1e-3 && span(r, 1).1.abs() < 1e-3));
    let house: Vec<_> = floor.iter().filter(|r| r.object != garage && r.material.starts_with("frame-")).collect();
    assert!(house.len() > 12 && (to - from - 4.04).abs() < 1e-3, "{from} {to}");
    assert!(house.iter().all(|r| span(r, 0).1 < from + 1e-6), "no wood in it");
    // A stem wall under the wall between them, that the finished house has not.
    let stems = |g: &ViewGeometry| g.rings.iter().filter(|r| r.material == "foundation").map(|r| span(r, 0)).collect::<Vec<_>>();
    let own: Vec<_> = stems(&g).into_iter().filter(|s| (s.1 - from).abs() < 1e-3 && (s.1 - s.0 - 0.2).abs() < 1e-3).collect();
    let plain = made(&mut m, along(false));
    assert_eq!((own.len(), stems(&g).len(), stems(&plain).len()), (1, 3, 2));
}

/// The concrete floor of a garage stays where the frame shows, and goes out under its walls; nothing of that shows in the
/// finished house.
#[test]
fn a_garage_keeps_its_concrete_where_the_frame_shows() {
    let mut m = with_a_garage();
    let garage = m.rooms[1].id;
    let bare = |m: &ArchModel| cadcraft_arch3d::build(&ArchModel { frame: None, ..m.clone() });
    assert_eq!(cadcraft_arch3d::build(&m).digest(), bare(&m).digest(), "a frame that is not shown changes nothing");
    m.frame.as_mut().unwrap().whole = true;
    let scene = cadcraft_arch3d::build(&m);
    let of = |id: ArchId, name: &str| scene.meshes.iter().filter(|x| x.object == id && x.material.starts_with(name)).count();
    assert_eq!((of(garage, "floor-concrete"), of(garage, "slab"), of(garage, "ceiling")), (1, 1, 0));
    assert!(!scene.meshes.iter().any(|x| x.object == garage && ["frame-joist", "frame-rim"].contains(&x.material.as_str())));
    assert!(of(m.rooms[0].id, "frame-joist") > 0);
    let stem = |s: &cadcraft_arch3d::Scene3d| s.meshes.iter().filter(|x| x.material == "foundation").count();
    assert_eq!(stem(&scene), stem(&bare(&m)) + 1);
    // One that is a garage by its door alone has the same floor, one with another type its joists.
    m.rooms[1].room_type = RoomType::Other;
    assert_eq!(cadcraft_arch3d::build(&m).digest(), scene.digest());
    m.rooms[1].room_type = RoomType::Utility;
    let scene = cadcraft_arch3d::build(&m);
    assert!(scene.meshes.iter().any(|x| x.object == garage && x.material == "frame-joist"));
}
