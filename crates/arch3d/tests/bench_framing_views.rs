//! What the drawings of the frame cost, in a house of two storeys with 24 rooms: views that do not show it cost the same
//! with and without a frame, and those that do stay within a budget (medians of 5, release).
#![allow(clippy::unwrap_used)]

use std::time::Instant;

use cadcraft_arch::frame::HouseFrame;
use cadcraft_arch::plan::framing::{FrameParts, framing_plan};
use cadcraft_arch3d::views::refresh;
use cadcraft_doc::arch::{ArchModel, ArchView, FrameSettings, Level, Opening, OpeningKind, Room, RoomType, ViewKind, Wall};
use cadcraft_geom::Vec2;

fn house() -> ArchModel {
    let mut m = ArchModel::default();
    m.levels = vec![Level { index: 0, ..Default::default() }, Level { index: 1, elevation: 2.7, ..Default::default() }];
    let (nx, ny, step) = (4, 3, 4.0);
    let at = |x: i32, y: i32| Vec2::new(f64::from(x) * step, f64::from(y) * step);
    for level in 0..2 {
        let mut wall = |a: Vec2, b: Vec2, exterior: bool| {
            let id = m.push_wall(Wall { base_level: level, exterior, height: 2.7, ..Wall::new(a, b, if exterior { 0.2 } else { 0.12 }) });
            m.push_opening(Opening { host: id, offset: 2.0, width: 1.2, height: 1.2, sill: 0.9, kind: OpeningKind::Window, ..Default::default() });
        };
        for x in 0..=nx {
            (0..ny).for_each(|y| wall(at(x, y), at(x, y + 1), x == 0 || x == nx));
        }
        for y in 0..=ny {
            (0..nx).for_each(|x| wall(at(x, y), at(x + 1, y), y == 0 || y == ny));
        }
        for (x, y) in (0..nx).flat_map(|x| (0..ny).map(move |y| (x, y))) {
            let (a, b) = (at(x, y) + Vec2::new(0.1, 0.1), at(x + 1, y + 1) - Vec2::new(0.1, 0.1));
            let polygon = vec![a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)];
            m.push_room(Room { polygon, level, room_type: RoomType::Living, ..Default::default() });
        }
    }
    m
}

fn views(framing: bool) -> Vec<ArchView> {
    let elevation = |look| ArchView { look, framing: false, ..Default::default() };
    let section = ArchView { kind: ViewKind::Section, look: [1.0, 0.0], cut: Some([[7.0, 20.0], [7.0, -5.0]]), framing, ..Default::default() };
    vec![elevation([0.0, 1.0]), elevation([0.0, -1.0]), elevation([1.0, 0.0]), elevation([-1.0, 0.0]), section]
}

#[test]
fn views_cost_the_same_with_a_frame_and_its_drawings_stay_within_their_budget() {
    let on = |whole: bool| Some(FrameSettings { enabled: true, whole, ..Default::default() });
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let median = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    // In turns, so that a busy moment meets them all.
    let cases = [
        ("no frame", None, views(false)),
        ("a frame", on(false), views(false)),
        ("a frame shown", on(true), views(false)),
        ("framed section", on(false), views(true)),
    ];
    let mut took = vec![Vec::new(); cases.len()];
    let mut m = house();
    for round in 0..5 {
        for (k, (_, frame, list)) in cases.iter().enumerate() {
            m.frame.clone_from(frame);
            m.views.clone_from(list);
            let t = Instant::now();
            assert_eq!(refresh(&mut m, round), 5);
            took[k].push(ms(t));
        }
    }
    let took: Vec<f64> = took.into_iter().map(median).collect();
    m.frame = on(false);
    let house = HouseFrame::make(&m, None);
    let plan = median(
        (0..5)
            .map(|_| Instant::now())
            .map(|_| {
                let t = Instant::now();
                assert!(framing_plan(&m, &house, Some(1), FrameParts::ALL).labels.len() > 20);
                ms(t)
            })
            .collect(),
    );
    let walls: Vec<ArchView> =
        m.walls.iter().take(20).map(|w| ArchView { wall: Some(w.id), look: [0.6, 0.8], framing: true, ..Default::default() }).collect();
    let drawings = median(
        (0..5)
            .map(|k| {
                m.views.clone_from(&walls);
                let t = Instant::now();
                refresh(&mut m, 100 + k);
                ms(t)
            })
            .collect(),
    );
    for ((name, ..), t) in cases.iter().zip(&took) {
        println!("4 elevations and a section, {name}: {t:.1} ms");
    }
    println!("framing plan: {plan:.1} ms; 20 drawings of walls: {drawings:.1} ms");
    if !cfg!(debug_assertions) {
        assert!(took[1] < took[0] * 1.3 + 1.0 && took[2] < took[0] * 1.3 + 1.0, "a view without framing costs the same: {took:?}");
        assert!(took[3] < took[0] * 2.0 + 5.0, "one framed section: {took:?}");
        assert!(plan < 20.0, "framing plan: {plan:.1} ms (budget 20 ms)");
        assert!(drawings < 100.0, "20 drawings of walls: {drawings:.1} ms (budget 100 ms)");
    }
}
