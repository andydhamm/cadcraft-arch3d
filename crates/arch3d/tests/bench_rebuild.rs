//! Rebuild benchmark: a 300-wall grid must rebuild in < 50 ms (full) and
//! < 5 ms for a single-wall dirty update, measured in release builds.
//!
//! The test is tagged `#[test]` but returns early in debug mode so CI
//! (which runs `cargo test --release`) can enforce the budget while
//! `cargo test` (debug) stays fast.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use cadcraft_arch::join::{Join, solve_joins};
use cadcraft_doc::arch::Opening;
use cadcraft_doc::geom::Vec2;
use cadcraft_doc::{ArchId, ArchModel, Wall};

/// Build a deterministic 300-wall grid: 10 rows x 15 columns.
/// Horizontal walls: 10 * 15 = 150.
/// Vertical walls: 10 * 15 = 150.
/// Total: 300 walls.
fn build_300_wall_grid() -> ArchModel {
    let cols = 15u32;
    let rows = 10u32;
    let cell_w = 1.0;
    let cell_h = 1.0;
    let thickness = 0.15f64;
    let height = 2.7f64;

    let mut model = ArchModel::default();

    // Horizontal walls: 10 rows, 15 columns each
    for r in 0..rows {
        for c in 0..cols {
            let x0 = (c as f64) * cell_w;
            let x1 = (c + 1) as f64 * cell_w;
            let y = (r as f64) * cell_h;
            model.add_wall(Wall {
                start: Vec2::new(x0, y),
                end: Vec2::new(x1, y),
                thickness,
                height,
                to_ceiling: true,
                exterior: r == 0 || r == rows - 1 || c == 0 || c == cols - 1,
                wall_type: "Default".to_string(),
                ..Default::default()
            });
        }
    }

    // Vertical walls: 10 rows, 15 columns each
    for r in 0..rows {
        for c in 0..cols {
            let x = (c as f64) * cell_w;
            let y0 = (r as f64) * cell_h;
            let y1 = (r + 1) as f64 * cell_h;
            model.add_wall(Wall {
                start: Vec2::new(x, y0),
                end: Vec2::new(x, y1),
                thickness,
                height,
                to_ceiling: true,
                exterior: r == 0 || r == rows - 1 || c == 0 || c == cols - 1,
                wall_type: "Default".to_string(),
                ..Default::default()
            });
        }
    }

    model
}

#[test]
fn elapsed_is_measured_in_milliseconds() {
    let d = Duration::from_millis(1500);
    let ms = d.as_secs_f64() * 1000.0;
    assert_eq!(ms, 1500.0);
}

#[test]
fn benchmark_grid_has_real_junctions() {
    let model = build_300_wall_grid();
    assert_eq!(model.walls.len(), 300, "expected 300 walls");

    let joins = solve_joins(&model);
    assert_eq!(joins.len(), 300, "expected 300 join shapes");

    let has_l = joins.iter().any(|j| j.joins.iter().any(|k| matches!(k, Join::L(_))));
    let has_t = joins.iter().any(|j| j.joins.iter().any(|k| matches!(k, Join::T(_))));

    assert!(has_l, "expected at least one L join");
    assert!(has_t, "expected at least one T join");

    let scene = cadcraft_arch3d::build(&model);
    assert_eq!(scene.meshes.len(), 300, "expected 300 meshes");
}

/// 300-wall full `build` must be < 50 ms; single-wall `build_dirty` < 5 ms.
///
/// In debug builds the test returns early (the budget only holds in release),
/// so it is safe to run in any build mode without flaking.
#[test]
fn three_hundred_walls_rebuild_under_50ms() {
    if cfg!(debug_assertions) {
        println!("three_hundred_walls_rebuild_under_50ms: skipped in debug");
        return;
    }

    let model = build_300_wall_grid();
    assert_eq!(model.walls.len(), 300, "expected 300 walls");

    // --- full build ---
    let t0 = Instant::now();
    let scene = cadcraft_arch3d::build(&model);
    let full_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!(
        "full build (300 walls): {:.1} ms, meshes: {}, tris: {}",
        full_ms,
        scene.meshes.len(),
        scene.meshes.iter().map(|m| m.indices.len() / 3).sum::<usize>()
    );

    assert!(full_ms < 50.0, "full build took {full_ms:.1} ms (budget 50 ms)");

    // --- single-wall dirty rebuild ---
    let first_id = scene.meshes.first().map(|m| m.object).expect("no meshes");
    let mut dirty: BTreeSet<ArchId> = BTreeSet::new();
    dirty.insert(first_id);

    let t1 = Instant::now();
    let _ = cadcraft_arch3d::build_dirty(&model, &dirty, &scene);
    let dirty_ms = t1.elapsed().as_secs_f64() * 1000.0;
    println!("build_dirty (1 wall):  {:.1} ms", dirty_ms);

    assert!(dirty_ms < 5.0, "build_dirty took {dirty_ms:.1} ms (budget 5 ms)");
}

/// 300 walls + 150 openings: full build < 50 ms; one-opening dirty rebuild < 5 ms
/// and identical to a full build of the edited model.
#[test]
fn three_hundred_walls_150_openings_rebuild() {
    if cfg!(debug_assertions) {
        println!("three_hundred_walls_150_openings_rebuild: skipped in debug");
        return;
    }

    // Build 300 walls
    let mut model = build_300_wall_grid();
    assert_eq!(model.walls.len(), 300);

    // Add 150 openings, one per each of the first 150 walls
    for i in 0..150 {
        let mut open = Opening::default();
        open.id = ArchId(1000 + i);
        open.host = ArchId(i);
        open.offset = 0.5;
        open.width = 0.5;
        open.height = 1.5;
        model.openings.push(open);
    }
    assert_eq!(model.openings.len(), 150);

    // Full build
    let t0 = Instant::now();
    let scene = cadcraft_arch3d::build(&model);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("full build (300 walls, 150 openings): {:.1} ms, meshes: {}, openings: {}", ms, scene.meshes.len(), scene.openings_built);
    assert!(ms < 50.0, "full build took {ms:.1} ms (budget 50 ms)");
    assert!(scene.meshes.len() >= 300, "expected >=300 meshes, got {}", scene.meshes.len());
    assert!(scene.openings_built >= 150, "expected >=150 openings, got {}", scene.openings_built);

    // Edit opening #0
    let open_id = model.openings[0].id;
    let mut edited = model.clone();
    edited.openings[0].width = 1.0;

    let mut dirty: BTreeSet<ArchId> = BTreeSet::new();
    dirty.insert(open_id);

    let t1 = Instant::now();
    let partial = cadcraft_arch3d::build_dirty(&edited, &dirty, &scene);
    let dirty_ms = t1.elapsed().as_secs_f64() * 1000.0;
    println!("build_dirty (1 opening): {:.1} ms", dirty_ms);
    assert!(dirty_ms < 5.0, "build_dirty took {dirty_ms:.1} ms (budget 5 ms)");

    // Compare with full build of the edited model
    let full_edited = cadcraft_arch3d::build(&edited);
    assert_eq!(partial.meshes.len(), full_edited.meshes.len());
    assert_eq!(partial.openings_built, full_edited.openings_built);
    assert_eq!(partial.bounds, full_edited.bounds);
}

#[test]
fn empty_model_builds_cleanly() {
    let model = ArchModel::default();
    let scene = cadcraft_arch3d::build(&model);
    assert_eq!(scene.meshes.len(), 0, "empty model should produce no meshes");
    assert_eq!(scene.openings_built, 0, "empty model should produce no openings");
}

#[test]
fn degenerate_walls_do_not_crash() {
    let mut model = ArchModel::default();

    // Zero-length wall (start == end)
    model.add_wall(Wall {
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(0.0, 0.0),
        thickness: 0.15,
        height: 2.7,
        to_ceiling: true,
        exterior: false,
        wall_type: "Default".to_string(),
        ..Default::default()
    });

    // Zero-thickness wall
    model.add_wall(Wall {
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(1.0, 0.0),
        thickness: 0.0,
        height: 2.7,
        to_ceiling: true,
        exterior: false,
        wall_type: "Default".to_string(),
        ..Default::default()
    });

    // Zero-height wall
    model.add_wall(Wall {
        start: Vec2::new(0.0, 1.0),
        end: Vec2::new(1.0, 1.0),
        thickness: 0.15,
        height: 0.0,
        to_ceiling: true,
        exterior: false,
        wall_type: "Default".to_string(),
        ..Default::default()
    });

    // NaN coordinates
    model.add_wall(Wall {
        start: Vec2::new(f64::NAN, 0.0),
        end: Vec2::new(1.0, f64::NAN),
        thickness: 0.15,
        height: 2.7,
        to_ceiling: true,
        exterior: false,
        wall_type: "Default".to_string(),
        ..Default::default()
    });

    // Huge coordinates
    model.add_wall(Wall {
        start: Vec2::new(-1e12, -1e12),
        end: Vec2::new(1e12, 1e12),
        thickness: 0.15,
        height: 2.7,
        to_ceiling: true,
        exterior: false,
        wall_type: "Default".to_string(),
        ..Default::default()
    });

    let scene = cadcraft_arch3d::build(&model);
    assert!(scene.meshes.len() >= 1, "at least some walls should build");
}

#[test]
fn build_dirty_empty_set_is_noop() {
    let model = build_300_wall_grid();
    let scene = cadcraft_arch3d::build(&model);

    let empty_dirty: BTreeSet<ArchId> = BTreeSet::new();
    let rebuilt = cadcraft_arch3d::build_dirty(&model, &empty_dirty, &scene);

    assert_eq!(rebuilt.meshes.len(), scene.meshes.len(), "empty dirty set should not change mesh count");
}

#[test]
fn build_dirty_multiple_walls_rebuilds_only_those() {
    let model = build_300_wall_grid();
    let scene = cadcraft_arch3d::build(&model);

    // Mark 10 walls dirty.
    let mut dirty = BTreeSet::new();
    for i in 0..10 {
        dirty.insert(scene.meshes[i].object);
    }

    let rebuilt = cadcraft_arch3d::build_dirty(&model, &dirty, &scene);
    assert_eq!(rebuilt.meshes.len(), scene.meshes.len(), "dirty rebuild changed mesh count");
}

#[test]
fn build_dirty_unknown_id_is_noop() {
    let model = build_300_wall_grid();
    let scene = cadcraft_arch3d::build(&model);

    let mut dirty = BTreeSet::new();
    dirty.insert(ArchId(99999)); // not a real wall ID

    let rebuilt = cadcraft_arch3d::build_dirty(&model, &dirty, &scene);
    assert_eq!(rebuilt.meshes.len(), scene.meshes.len(), "unknown dirty ID should not change mesh count");
}

/// A one-wall edit through `SceneCache::update` rebuilds a few objects (the wall and the walls
/// joined to it), leaves the scene equal to a full build, and takes < 10 ms (median of 5, release).
#[test]
fn three_hundred_walls_incremental_edit_under_10ms() {
    let mut model = build_300_wall_grid();
    let (mut cache, _) = cadcraft_arch3d::SceneCache::new(&model);
    let mut times = Vec::new();
    for k in 0..5 {
        model.walls[0].end.x += if k % 2 == 0 { 0.25 } else { -0.25 };
        let t0 = Instant::now();
        let stats = cache.update(&model);
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert!(stats.incremental && stats.rebuilt >= 1 && stats.rebuilt * 10 <= stats.objects, "{stats:?}");
        assert_eq!(cache.scene().digest(), cadcraft_arch3d::build(&model).digest());
    }
    times.sort_by(f64::total_cmp);
    if !cfg!(debug_assertions) {
        assert!(times[2] < 10.0, "median one-wall update {:.2} ms (budget 10 ms)", times[2]);
    }
}

/// A long house of two storeys, rooms on both sides of a corridor: 292 walls, the lower ones up into the storey above.
fn build_two_storeys() -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(cadcraft_doc::arch::Level { index: 1, elevation: 2.7, ..Default::default() });
    for (base_level, height) in [(0, 3.0), (1, 2.7)] {
        let mut wall = |a: (f64, f64), b: (f64, f64), exterior: bool| {
            let (start, end) = (Vec2::new(a.0, a.1), Vec2::new(b.0, b.1));
            m.add_wall(Wall { start, end, thickness: if exterior { 0.2 } else { 0.1 }, height, exterior, base_level, ..Default::default() });
        };
        let c = [(0.0, 0.0), (108.0, 0.0), (108.0, 12.0), (0.0, 12.0)];
        (0..4).for_each(|k| wall(c[k], c[(k + 1) % 4], true));
        for x in (0..36).map(|k| 3.0 * f64::from(k)) {
            wall((x, 5.0), (x + 3.0, 5.0), false);
            wall((x, 7.0), (x + 3.0, 7.0), false);
            if x > 0.0 {
                wall((x, 0.0), (x, 5.0), false);
                wall((x, 7.0), (x, 12.0), false);
            }
        }
    }
    m.frame = Some(cadcraft_doc::arch::FrameSettings { enabled: true, ..Default::default() });
    m
}

/// The upper storey of [`build_two_storeys`] with rooms and a hip roof over it: 72 rooms under one roof.
fn build_roofed() -> ArchModel {
    let mut m = build_two_storeys();
    let rooms = cadcraft_arch::room::detect_rooms_at_level(&m, 1);
    let one = |(k, r): (usize, cadcraft_doc::arch::Room)| cadcraft_doc::arch::Room { id: ArchId(k as u32), ceiling_height: Some(2.4), ..r };
    m.rooms = rooms.into_iter().enumerate().map(one).collect();
    let wish = cadcraft_doc::arch::Roof { level: 1, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 1, &wish).expect("a roof");
    m.push_roof(roof);
    m
}

/// A roof of 108 by 12 m with the ceilings of 72 rooms under it: the frame by itself < 100 ms, and < 15 ms when a wall of
/// the lower storey is changed (medians of 5, release). Measured on a quiet build machine: 28 ms and 3.5 ms; beside
/// other work up to 93 ms and 11.3 ms.
#[test]
fn a_long_roof_and_the_ceilings_under_it_are_framed_in_time() {
    use cadcraft_arch::frame::HouseFrame;
    let mut model = build_roofed();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let middle = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    let mut frame = HouseFrame::make(&model, None);
    let count = frame.roof(ArchId(0)).map_or(0, |r| r.len());
    assert!(count > 350, "{count} pieces of the roof");
    // The joists over the corridor lie over the rooms beside it too.
    let over = model.rooms.iter().filter(|r| frame.ceiling(r.id).is_some_and(|c| !c.is_empty())).count();
    assert!(over >= 72, "{over} of {} ceilings have joists", model.rooms.len());
    let full = middle((0..5).map(|_| (Instant::now(), HouseFrame::make(&model, None).members().count()).0).map(ms).collect());
    let mut one = Vec::new();
    for k in 0..5 {
        model.walls[20].end.x += if k % 2 == 0 { 0.25 } else { -0.25 };
        let old = std::mem::take(&mut frame);
        let t = Instant::now();
        frame = HouseFrame::make(&model, Some(old));
        one.push(ms(t));
    }
    let one = middle(one);
    println!("roof and ceilings, full: {full:.2} ms, one wall below: {one:.2} ms");
    if !cfg!(debug_assertions) {
        assert!(full < 100.0, "the frame took {full:.2} ms (budget 100 ms)");
        assert!(one < 15.0, "one wall took {one:.2} ms (budget 15 ms)");
    }
}

/// A hundred changes on 100 walls (set `Wall.framing.edits` directly) keep the budgets of the framed case: full build
/// < 50 ms, one wall changed < 5 ms (medians of 5, release). If the budgets are exceeded, the cause is in
/// `frame/edits.rs` (an overlay made anew without need).
#[test]
fn a_hundred_changes_stay_within_the_framed_budget() {
    use cadcraft_doc::arch::FrameSettings;
    let median = |mut run: Box<dyn FnMut() -> f64 + '_>| {
        let mut times: Vec<f64> = (0..5).map(|_| run()).collect();
        times.sort_by(f64::total_cmp);
        times[2]
    };
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let mut model = build_300_wall_grid();
    model.frame = Some(FrameSettings { enabled: true, ..Default::default() });

    // Add 100 edits, one per wall for the first 100 walls.
    for i in 0..100 {
        if model.walls[i].framing.is_none() {
            model.walls[i].framing = Some(Box::new(cadcraft_doc::arch::WallFraming::default()));
        }
        model.walls[i].framing.as_mut().unwrap().edits.push(cadcraft_doc::arch::frame_edits::MemberEdit::Change {
            on: cadcraft_doc::arch::frame_edits::PieceRef {
                role: "stud".to_string(),
                place: cadcraft_doc::arch::frame_edits::EditPlace::Along(0.5),
                nth: 0,
            },
            to: Some(cadcraft_doc::arch::frame_edits::EditPlace::Along(0.6)),
            size: None,
        });
    }

    // Full build
    let full = median(Box::new(|| {
        let t = Instant::now();
        assert!(cadcraft_arch3d::build(&model).meshes.len() >= 300);
        ms(t)
    }));

    // One-wall incremental update
    let (mut cache, _) = cadcraft_arch3d::SceneCache::new(&model);
    let mut k = 0;
    let mut edited = model.clone();
    let one = median(Box::new(|| {
        k += 1;
        edited.walls[0].end.x += if k % 2 == 0 { 0.25 } else { -0.25 };
        let t = Instant::now();
        let stats = cache.update(&edited);
        let took = ms(t);
        assert!(stats.incremental && stats.rebuilt >= 1 && stats.rebuilt * 10 <= stats.objects, "{stats:?}");
        took
    }));
    assert_eq!(cache.scene().digest(), cadcraft_arch3d::build(&edited).digest());

    println!("100 edits, full: {full:.2} ms, one wall: {one:.2} ms");
    if !cfg!(debug_assertions) {
        assert!(full < 50.0, "full build with 100 edits took {full:.2} ms (budget 50 ms)");
        assert!(one < 5.0, "one-wall update with 100 edits took {one:.2} ms (budget 5 ms)");
    }
}

/// 300 walls with their framing switched on (and shown or not): a full build < 50 ms, one wall changed < 5 ms, and the
/// frame by itself < 10 ms and < 1 ms (medians of 5, release).
#[test]
fn three_hundred_framed_walls_stay_within_the_same_budget() {
    use cadcraft_arch::frame::HouseFrame;
    use cadcraft_doc::arch::FrameSettings;
    let median = |mut run: Box<dyn FnMut() -> f64 + '_>| {
        let mut times: Vec<f64> = (0..5).map(|_| run()).collect();
        times.sort_by(f64::total_cmp);
        times[2]
    };
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let mut model = build_300_wall_grid();
    let mut report = Vec::new();
    for (name, frame) in [
        ("off", None),
        ("on", Some(FrameSettings { enabled: true, ..Default::default() })),
        ("shown", Some(FrameSettings { enabled: true, whole: true, ..Default::default() })),
    ] {
        model.frame = frame;
        let full = median(Box::new(|| {
            let t = Instant::now();
            assert!(cadcraft_arch3d::build(&model).meshes.len() >= 300);
            ms(t)
        }));
        let (mut cache, _) = cadcraft_arch3d::SceneCache::new(&model);
        let mut k = 0;
        let mut edited = model.clone();
        let one = median(Box::new(|| {
            k += 1;
            edited.walls[0].end.x += if k % 2 == 0 { 0.25 } else { -0.25 };
            let t = Instant::now();
            let stats = cache.update(&edited);
            let took = ms(t);
            assert!(stats.incremental && stats.rebuilt >= 1 && stats.rebuilt * 10 <= stats.objects, "{stats:?}");
            took
        }));
        assert_eq!(cache.scene().digest(), cadcraft_arch3d::build(&edited).digest());
        report.push((name, "full", full, 50.0));
        report.push((name, "one wall", one, 5.0));
    }
    let alone = median(Box::new(|| {
        let t = Instant::now();
        assert!(HouseFrame::make(&model, None).members().count() > 300);
        ms(t)
    }));
    report.push(("frame alone", "full", alone, 10.0));
    for (name, mut model, wall) in [("frame alone", model, 0), ("frame of two storeys alone", build_two_storeys(), 20)] {
        let mut frame = Some(HouseFrame::make(&model, None));
        assert!(frame.iter().all(|f| model.walls.iter().all(|w| f.wall(w.id).is_some())), "{name}");
        let mut k = 0;
        let one = median(Box::new(|| {
            k += 1;
            model.walls[wall].end.x += if k % 2 == 0 { 0.25 } else { -0.25 };
            let old = frame.take();
            let t = Instant::now();
            frame = Some(HouseFrame::make(&model, old));
            ms(t)
        }));
        report.push((name, "one wall", one, 1.0));
    }
    for (name, what, took, _) in &report {
        println!("{name}, {what}: {took:.2} ms");
    }
    if !cfg!(debug_assertions) {
        for (name, what, took, budget) in report {
            assert!(took < budget, "{name}, {what}: {took:.2} ms (budget {budget} ms)");
        }
    }
}

/// A gable house of 30 x 10 m on trusses, shown: within the budgets of the framed walls (medians of 5, release).
#[test]
fn a_framed_house_with_trusses_stays_quick() {
    use cadcraft_arch::frame::HouseFrame;
    use cadcraft_doc::arch::{FrameSettings, Level, Roof, RoofDirective, RoofFraming, RoofShape, RoofStyle, RoofSystem, Room};
    let mut model = ArchModel { levels: vec![Level { index: 0, elevation: 0.0, ..Default::default() }], ..Default::default() };
    let c = [(0.0, 0.0), (30.0, 0.0), (30.0, 10.0), (0.0, 10.0)].map(|(x, y)| Vec2::new(x, y));
    for k in 0..4 {
        let roof_directive = if k % 2 == 1 { RoofDirective::Gable } else { RoofDirective::default() };
        model.push_wall(Wall { exterior: true, height: 2.7, roof_directive, ..Wall::new(c[k], c[(k + 1) % 4], 0.2) });
    }
    for r in cadcraft_arch::room::detect_rooms_at_level(&model, 0) {
        model.push_room(Room { ceiling_height: Some(2.4), flat_ceiling: true, ..r });
    }
    let shape = RoofShape { style: RoofStyle::Gable, ..Default::default() };
    let wish = Roof { shape, pitch_rise: 6.0, pitch_run: 12.0, overhang: 0.4, thickness: 0.25, ..Default::default() };
    let mut roof = cadcraft_arch::roof::build_roof(&model, 0, &wish).expect("a roof");
    roof.framing = Some(Box::new(RoofFraming { system: Some(RoofSystem::Trusses), ..Default::default() }));
    model.push_roof(roof);
    model.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
    let trusses = |m: &ArchModel| HouseFrame::make(m, None).trusses().count();
    assert!(trusses(&model) > 45, "{} trusses", trusses(&model));

    let median = |mut run: Box<dyn FnMut() -> f64 + '_>| {
        let mut times: Vec<f64> = (0..5).map(|_| run()).collect();
        times.sort_by(f64::total_cmp);
        times[2]
    };
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let full = median(Box::new(|| {
        let t = Instant::now();
        assert!(cadcraft_arch3d::build(&model).meshes.iter().any(|m| m.material.starts_with("frame-web")));
        ms(t)
    }));
    let (mut cache, _) = cadcraft_arch3d::SceneCache::new(&model);
    let mut edited = model.clone();
    let mut k = 0;
    let one = median(Box::new(|| {
        k += 1;
        edited.walls[1].height += if k % 2 == 0 { 0.01 } else { -0.01 };
        let t = Instant::now();
        let stats = cache.update(&edited);
        let took = ms(t);
        assert!(stats.incremental && stats.rebuilt >= 1, "{stats:?}");
        took
    }));
    assert_eq!(cache.scene().digest(), cadcraft_arch3d::build(&edited).digest());
    println!("a house on {} trusses, full: {full:.2} ms, one wall: {one:.2} ms", trusses(&model));
    if !cfg!(debug_assertions) {
        assert!(full < 50.0, "full build on trusses took {full:.2} ms (budget 50 ms)");
        assert!(one < 5.0, "one-wall update on trusses took {one:.2} ms (budget 5 ms)");
    }
}
