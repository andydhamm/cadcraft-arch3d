use std::collections::BTreeSet;

use cadcraft_arch3d::{ObjectKey, ObjectKind, Scene3d, SceneCache, changed_objects, object_key};
use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::Vec2;

#[test]
fn object_keys_tell_a_wall_from_an_opening_with_the_same_id() {
    let wall = cadcraft_arch3d::Mesh::new("wall", ArchId(3));
    let opening = cadcraft_arch3d::Mesh::new("window-glass", ArchId(3));
    let wall_key = object_key(&wall);
    let opening_key = object_key(&opening);
    assert_eq!(wall_key.kind, ObjectKind::Wall);
    assert_eq!(opening_key.kind, ObjectKind::Opening);
    assert_ne!(wall_key, opening_key);
}

#[test]
fn changed_objects_finds_one_moved_wall() {
    let mut prev = ArchModel::default();
    prev.walls.push(Wall { id: ArchId(0), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() });

    let mut next = prev.clone();
    next.walls[0].start.x += 0.5;
    next.walls[0].end.x += 0.5;

    let changed = changed_objects(&prev, &next).expect("wall move should be object-local");
    assert_eq!(changed, BTreeSet::from([ObjectKey { kind: ObjectKind::Wall, ..Default::default() }]));
}

#[test]
fn changed_objects_is_none_when_a_level_changes() {
    let mut prev = ArchModel::default();
    prev.levels.push(cadcraft_doc::arch::Level { index: 0, elevation: 0.0, ceiling_height: 2.4, ..Default::default() });
    let mut next = prev.clone();
    next.levels[0].elevation = 1.0;

    assert!(changed_objects(&prev, &next).is_none());
}

#[test]
fn update_without_edits_rebuilds_nothing() {
    let model = ArchModel::default();
    let (mut cache, _) = SceneCache::new(&model);
    let stats = cache.update(&model);
    assert_eq!(stats.rebuilt, 0);
    assert!(stats.incremental);
    assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest());
}

#[test]
fn incremental_digest_equals_full_after_random_edits() {
    let mut model = ArchModel::default();
    for i in 0..60 {
        let x0 = i as f64;
        let x1 = x0 + 1.0;
        model.walls.push(Wall {
            id: ArchId(i),
            start: Vec2::new(x0, 0.0),
            end: Vec2::new(x1, 0.0),
            thickness: 0.2,
            height: 2.4,
            ..Default::default()
        });
    }

    let mut cache = SceneCache::new(&model).0;
    let mut state = 1u64;
    for _ in 0..60 {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        let idx = (state % model.walls.len() as u64) as usize;
        let mut next = model.clone();
        let delta = if (state & 1) == 0 { 0.15 } else { -0.15 };
        next.walls[idx].start.x += delta;
        next.walls[idx].end.x += delta;
        if idx < 30 {
            if let Some(opening) = next.openings.first_mut() {
                opening.width = (opening.width + 0.05).max(0.4);
            }
        }
        let stats = cache.update(&next);
        assert!(stats.rebuilt <= stats.objects, "rebuilt overcount: {stats:?}");
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest(), "digest mismatch after random edit");
        model = next;
    }
}

#[test]
fn digest_ignores_mesh_order() {
    let mut model = ArchModel::default();
    model.walls.push(Wall { id: ArchId(0), start: Vec2::new(0.0, 0.0), end: Vec2::new(2.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() });
    let scene = Scene3d::build(&model);
    let mut swapped = scene.clone();
    swapped.meshes.reverse();
    assert_eq!(scene.digest(), swapped.digest());
}

#[test]
fn one_wall_edit_rebuilds_its_neighbours_and_their_openings_only() {
    let mut model = ArchModel::default();
    model.walls.push(Wall { id: ArchId(0), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() });
    model.walls.push(Wall { id: ArchId(1), start: Vec2::new(4.0, 0.0), end: Vec2::new(4.0, 3.0), thickness: 0.2, height: 2.4, ..Default::default() });
    model.walls.push(Wall { id: ArchId(2), start: Vec2::new(0.0, 3.0), end: Vec2::new(4.0, 3.0), thickness: 0.2, height: 2.4, ..Default::default() });
    let mut opening = cadcraft_doc::arch::Opening::default();
    opening.id = ArchId(3);
    opening.host = ArchId(1);
    opening.offset = 1.0;
    opening.width = 0.8;
    opening.height = 1.8;
    model.openings.push(opening);

    let mut cache = SceneCache::new(&model).0;
    let mut edited = model.clone();
    edited.walls[1].start.x += 0.2;
    edited.walls[1].end.x += 0.2;
    let stats = cache.update(&edited);
    assert!(stats.rebuilt <= 6, "rebuilt too many objects: {stats:?}");
    assert_eq!(cache.scene().digest(), Scene3d::build(&edited).digest());
}

#[test]
fn add_and_remove_wall_through_cache() {
    let mut model = ArchModel::default();
    model.walls.push(Wall { id: ArchId(0), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() });

    let mut cache = SceneCache::new(&model).0;
    assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest());

    // Add a wall
    let mut next = model.clone();
    next.walls.push(Wall { id: ArchId(1), start: Vec2::new(4.0, 0.0), end: Vec2::new(4.0, 3.0), thickness: 0.2, height: 2.4, ..Default::default() });
    let stats = cache.update(&next);
    assert!(stats.rebuilt > 0, "adding a wall should rebuild something");
    assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest(), "digest mismatch after adding wall");

    // Remove the wall
    let mut next2 = next.clone();
    next2.walls.pop();
    let stats2 = cache.update(&next2);
    assert!(stats2.rebuilt > 0, "removing a wall should rebuild something");
    assert_eq!(cache.scene().digest(), Scene3d::build(&next2).digest(), "digest mismatch after removing wall");
    assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest(), "should be back to original");
}

#[test]
fn edit_opening_through_cache() {
    let mut model = ArchModel::default();
    model.walls.push(Wall {
        id: ArchId(0),
        start: Vec2::new(0.0, 0.0),
        end: Vec2::new(10.0, 0.0),
        thickness: 0.2,
        height: 2.4,
        ..Default::default()
    });
    let mut opening = cadcraft_doc::arch::Opening::default();
    opening.id = ArchId(1);
    opening.host = ArchId(0);
    opening.offset = 5.0;
    opening.width = 1.0;
    opening.height = 1.5;
    model.openings.push(opening);

    let mut cache = SceneCache::new(&model).0;
    assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest());

    // Widen the opening
    let mut next = model.clone();
    next.openings[0].width = 1.5;
    let stats = cache.update(&next);
    assert!(stats.rebuilt > 0, "editing an opening should rebuild something");
    assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest(), "digest mismatch after editing opening");

    // Move the opening
    let mut next2 = next.clone();
    next2.openings[0].offset = 3.0;
    let stats2 = cache.update(&next2);
    assert!(stats2.rebuilt > 0, "moving an opening should rebuild something");
    assert_eq!(cache.scene().digest(), Scene3d::build(&next2).digest(), "digest mismatch after moving opening");
}

#[test]
fn empty_model_then_add_wall() {
    let model = ArchModel::default();
    let mut cache = SceneCache::new(&model).0;
    assert_eq!(cache.scene().digest(), Scene3d::build(&model).digest());
    assert_eq!(cache.scene().meshes.len(), 0);

    // Add first wall to empty model
    let mut next = model.clone();
    next.walls.push(Wall { id: ArchId(0), start: Vec2::new(0.0, 0.0), end: Vec2::new(4.0, 0.0), thickness: 0.2, height: 2.4, ..Default::default() });
    let stats = cache.update(&next);
    assert!(stats.rebuilt > 0, "adding wall to empty model should rebuild");
    assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest(), "digest mismatch after adding first wall");
    assert_eq!(cache.scene().meshes.len(), 1);
}

#[test]
fn multiple_sequential_edits_stay_in_sync() {
    let mut model = ArchModel::default();
    for i in 0..10u32 {
        model.walls.push(Wall {
            id: ArchId(i),
            start: Vec2::new(i as f64 * 2.0, 0.0),
            end: Vec2::new(i as f64 * 2.0 + 1.5, 0.0),
            thickness: 0.2,
            height: 2.4,
            ..Default::default()
        });
    }

    let mut cache = SceneCache::new(&model).0;

    // 20 sequential edits, verifying at each step
    let mut state = 42u64;
    for _ in 0..20 {
        state = state.wrapping_mul(1103515245).wrapping_add(12345);
        let idx = (state % model.walls.len() as u64) as usize;
        let mut next = model.clone();
        let delta = ((state >> 16) % 100) as f64 / 100.0 - 0.5;
        next.walls[idx].end.x += delta;
        let stats = cache.update(&next);
        assert!(stats.incremental, "update should be incremental");
        assert_eq!(cache.scene().digest(), Scene3d::build(&next).digest(), "digest mismatch after sequential edit {}", idx);
        model = next;
    }
}

/// A house with a roof, its framing switched on, shown in part, in whole and hidden again while things change.
#[test]
fn a_framed_house_is_the_same_scene_after_every_change_as_built_anew() {
    use cadcraft_doc::arch::{FrameArea, FrameSettings, LumberSize, Opening, Room, RoomType, WallFraming};
    let at = |x: f64, y: f64| Vec2::new(x, y);
    let square = |x0: f64, x1: f64| vec![at(x0, -1.0), at(x1, -1.0), at(x1, 7.0), at(x0, 7.0)];
    let mut m = ArchModel::default();
    let c = [at(0.0, 0.0), at(8.0, 0.0), at(8.0, 6.0), at(0.0, 6.0)];
    (0..4).for_each(|i| drop(m.push_wall(Wall::new(c[i], c[(i + 1) % 4], 0.2))));
    m.push_opening(Opening { offset: 3.0, ..Default::default() });
    m.rooms.push(Room { polygon: vec![at(0.1, 0.1), at(7.9, 0.1), at(7.9, 5.9), at(0.1, 5.9)], room_type: RoomType::Living, ..Default::default() });
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &Default::default()).expect("a roof");
    m.push_roof(roof);
    let mut cache = SceneCache::new(&m).0;
    let frame = |f: FrameSettings| move |m: &mut ArchModel| m.frame = Some(f.clone());
    let on = || FrameSettings { enabled: true, ..Default::default() };
    let half = FrameSettings { areas: vec![FrameArea { level: None, ring: square(-1.0, 4.5) }], ..on() };
    let steps: Vec<Box<dyn Fn(&mut ArchModel)>> = vec![
        Box::new(frame(on())),
        Box::new(frame(half)),
        Box::new(|m| m.openings[0].width = 1.4),
        Box::new(|m| m.walls[1].start.x = 8.5),
        Box::new(frame(FrameSettings { whole: true, ..on() })),
        Box::new(|m| m.openings[0].offset = 2.0),
        Box::new(|m| m.walls[2].framing = Some(Box::new(WallFraming { bearing: Some(true), ..Default::default() }))),
        Box::new(|m| m.rooms[0].floor_height = Some(-0.2)),
        Box::new(frame(FrameSettings { whole: true, joist: LumberSize::named("2x8"), ..on() })),
        Box::new(|m| m.roofs[0].planes[0].thickness = 0.1),
        Box::new(|m| drop(m.walls.remove(3))),
        Box::new(|m| m.roofs.clear()),
        Box::new(frame(FrameSettings { whole: true, enabled: false, ..Default::default() })),
        Box::new(|m| m.frame = None),
    ];
    let mut drawn = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        step(&mut m);
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "step {k}");
        drawn.push(cache.scene().meshes.iter().filter(|x| x.material.starts_with("frame-")).count());
    }
    assert!(drawn[0] == 0 && drawn[1] > 0 && drawn[4] > drawn[3] && drawn[12..] == [0, 0], "{drawn:?}");
}
