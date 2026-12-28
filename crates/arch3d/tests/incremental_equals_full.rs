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

/// Two storeys on a basement of concrete with an inside wall, stairs and beams, one of them without rooms: what is
/// under a floor, in it and on it changes while its frame shows.
#[test]
fn framed_floors_are_the_same_scene_after_every_change_as_built_anew() {
    use cadcraft_arch::frame::{Framed, of_mesh};
    use cadcraft_doc::arch::{Beam, FrameArea, FrameSettings, Level, Room, RoomFraming, RoomType, Stair, WallFraming};
    let at = |x: f64, y: f64| Vec2::new(x, y);
    let rect = |x: f64, y: f64, to_x: f64, to_y: f64| vec![at(x, y), at(to_x, y), at(to_x, to_y), at(x, to_y)];
    let mut m = ArchModel::default();
    m.levels = [(0, 0.0), (1, 2.7), (2, 5.4)].map(|(index, elevation)| Level { index, elevation, structure: 0.3, ..Default::default() }).to_vec();
    let c = rect(0.0, 0.0, 9.0, 7.0);
    for base_level in 0..3 {
        for i in 0..4 {
            let cast = (base_level == 0).then(Default::default);
            m.push_wall(Wall { base_level, height: 2.7, exterior: true, cast, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        m.push_wall(Wall { base_level, height: 2.7, exterior: false, ..Wall::new(at(0.0, 3.0), at(9.0, 3.0), 0.12) });
    }
    let room = |level: u32, polygon: Vec<Vec2>, room_type: RoomType| Room { level, polygon, room_type, ..Default::default() };
    m.push_room(room(0, rect(0.1, 0.1, 8.9, 6.9), RoomType::Living));
    let front = m.push_room(room(1, rect(0.1, 0.1, 8.9, 2.94), RoomType::Living));
    m.push_room(room(1, rect(0.1, 3.06, 8.9, 6.9), RoomType::Living));
    let own = move |f: RoomFraming| {
        move |m: &mut ArchModel| m.rooms.iter_mut().filter(|r| r.id == front).for_each(|r| r.framing = Some(Box::new(f.clone())))
    };
    let wall = |k: usize, f: WallFraming| move |m: &mut ArchModel| m.walls[k].framing = Some(Box::new(f.clone()));
    let frame = |f: FrameSettings| move |m: &mut ArchModel| m.frame = Some(FrameSettings { enabled: true, ..f.clone() });
    let whole = || FrameSettings { whole: true, ..Default::default() };
    let part = FrameSettings { areas: vec![FrameArea { level: None, ring: rect(-1.0, 2.5, 10.0, 8.0) }], ..Default::default() };
    let steps: Vec<Box<dyn Fn(&mut ArchModel)>> = vec![
        Box::new(frame(Default::default())),
        Box::new(frame(whole())),
        Box::new(|m| {
            drop(m.push_stair(Stair {
                start: at(1.0, 5.0),
                from_level: 0,
                to_level: 1,
                well: vec![at(1.5, 4.5), at(4.5, 4.5), at(4.5, 5.5), at(1.5, 5.5)],
                ..Default::default()
            }))
        }),
        Box::new(own(RoomFraming { joist_direction: Some(0.0), blocking: Some(true), ..Default::default() })),
        Box::new(wall(4, WallFraming { bearing: Some(false), ..Default::default() })),
        Box::new(|m| m.walls[4].framing = None),
        Box::new(|m| m.walls[4].start.y = 3.6),
        Box::new(wall(5, WallFraming { balloon: Some(true), ..Default::default() })),
        Box::new(|m| drop(m.push_beam(Beam { start: at(0.0, 5.8), end: at(9.0, 5.8), bottom: Some(2.2), ..Default::default() }))),
        Box::new(|m| m.levels[1].structure = 0.24),
        Box::new(|m| m.levels[2].elevation = 5.5),
        Box::new(frame(FrameSettings { deck_thickness: Some(0.03), joist_spacing: Some(0.6), ..whole() })),
        Box::new(frame(part)),
        Box::new(|m| m.rooms.truncate(2)),
        Box::new(|m| drop(m.walls.remove(3))),
        Box::new(frame(FrameSettings { floors: false, ..whole() })),
        Box::new(|m| m.frame = None),
    ];
    let mut cache = SceneCache::new(&m).0;
    let mut drawn = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        let before = m.clone();
        step(&mut m);
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "step {k}");
        // Undone and done again it is the same too.
        cache.update(&before);
        assert_eq!(cache.scene().digest(), Scene3d::build(&before).digest(), "step {k} undone");
        cache.update(&m);
        let meshes = &cache.scene().meshes;
        let framed = |part: Framed| meshes.iter().filter(|x| of_mesh(&x.material).is_some_and(|(p, _)| p == part)).count();
        drawn.push((framed(Framed::Floor), framed(Framed::Level), meshes.iter().filter(|x| x.material.starts_with("ceiling")).count()));
    }
    assert_eq!(drawn[0], (0, 0, 3));
    // The ceilings under framed floors go, the one of the storey without rooms has a frame of its own.
    assert!(drawn[1].0 >= 6 && drawn[1].1 >= 2 && drawn[1].2 == 0, "{drawn:?}");
    assert_eq!((drawn[15].0, drawn[16].0, drawn[16].1), (0, 0, 0), "{drawn:?}");
}

/// Joists lie on a wall of concrete: it is drawn up to the plate under them while their frame shows, and whole without.
#[test]
fn concrete_ends_under_the_joists_that_lie_on_it() {
    use cadcraft_doc::arch::{FrameSettings, Level, Room, RoomType};
    let at = |x: f64, y: f64| Vec2::new(x, y);
    let mut m = ArchModel::default();
    m.levels = [(0, 0.0), (1, 2.7)].map(|(index, elevation)| Level { index, elevation, structure: 0.3, ..Default::default() }).to_vec();
    let c = [at(0.0, 0.0), at(6.0, 0.0), at(6.0, 5.0), at(0.0, 5.0)];
    for (base_level, cast) in [(0, Some(Default::default())), (1, None)] {
        for i in 0..4 {
            m.push_wall(Wall { base_level, height: 2.7, exterior: true, cast: cast.clone(), ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
    }
    let polygon = vec![at(0.1, 0.1), at(5.9, 0.1), at(5.9, 4.9), at(0.1, 4.9)];
    m.push_room(Room { level: 1, polygon, room_type: RoomType::Living, ..Default::default() });
    let top = |m: &ArchModel| {
        let scene = Scene3d::build(m);
        let wall = scene.meshes.iter().filter(|x| object_key(x).kind == ObjectKind::Wall && x.object == ArchId(0));
        wall.flat_map(|x| x.positions.iter().map(|p| p[2])).fold(f32::NEG_INFINITY, f32::max)
    };
    assert!((top(&m) - 2.7).abs() < 1e-4);
    m.frame = Some(FrameSettings { enabled: true, ..Default::default() });
    assert!((top(&m) - 2.7).abs() < 1e-4, "not shown, it changes nothing");
    m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() });
    // Under 18 mm of deck, a joist of 235 mm and a plate of 38 mm.
    assert!((top(&m) - (2.7 - 0.018 - 0.235 - 0.038)).abs() < 1e-4, "{}", top(&m));
}

/// A garage in line with the house: every change of what makes a room one, of its floor, of the walls round it and of
/// what stands on the floor over it.
#[test]
fn garages_and_walls_along_the_joists_are_the_same_scene_after_every_change_as_built_anew() {
    use cadcraft_doc::arch::{Finish, Foundation, FoundationKind, FrameSettings, Level, Opening, OpeningKind, Room, RoomType};
    let at = |x: f64, y: f64| Vec2::new(x, y);
    let rect = |x: f64, to_x: f64| vec![at(x, 0.1), at(to_x, 0.1), at(to_x, 6.9), at(x, 6.9)];
    let mut m = ArchModel::default();
    m.levels = [(0, 0.0), (1, 2.7)].map(|(index, elevation)| Level { index, elevation, structure: 0.3, ..Default::default() }).to_vec();
    let c = [at(0.0, 0.0), at(12.0, 0.0), at(12.0, 7.0), at(0.0, 7.0)];
    for base_level in 0..2 {
        for i in 0..4 {
            m.push_wall(Wall { base_level, height: 2.7, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
        }
        m.push_wall(Wall { base_level, height: 2.7, exterior: false, ..Wall::new(at(7.0, 0.0), at(7.0, 7.0), 0.12) });
        m.push_room(Room { level: base_level, polygon: rect(0.1, 6.94), room_type: RoomType::Living, ..Default::default() });
        m.push_room(Room { level: base_level, polygon: rect(7.06, 11.9), ..Default::default() });
    }
    m.push_foundation(Foundation { kind: FoundationKind::Stem, ..Default::default() });
    let door = Opening { host: m.walls[0].id, offset: 9.5, width: 2.6, height: 2.0, kind: OpeningKind::GarageDoor, ..Default::default() };
    let steps: Vec<Box<dyn Fn(&mut ArchModel)>> = vec![
        Box::new(|m| m.frame = Some(FrameSettings { enabled: true, ..Default::default() })),
        Box::new(move |m| drop(m.push_opening(door.clone()))),
        Box::new(|m| m.frame = Some(FrameSettings { enabled: true, whole: true, ..Default::default() })),
        Box::new(|m| m.rooms[1].room_type = RoomType::Utility),
        Box::new(|m| m.rooms[1].room_type = RoomType::Garage),
        Box::new(|m| m.rooms[1].floor_finish = Some(Finish::Wood)),
        Box::new(|m| m.rooms[1].floor_finish = None),
        Box::new(|m| (m.walls[4].start.x, m.walls[4].end.x) = (6.5, 6.5)),
        Box::new(|m| m.walls[1].thickness = 0.3),
        Box::new(|m| (m.walls[9].start.x, m.walls[9].end.x) = (4.1, 4.1)),
        Box::new(|m| m.walls[9].end.y = 3.0),
        Box::new(|m| drop(m.walls.remove(9))),
        Box::new(|m| m.openings.clear()),
        Box::new(|m| m.rooms[1].room_type = RoomType::Other),
        Box::new(|m| m.foundations.clear()),
        Box::new(|m| m.frame = None),
    ];
    let mut cache = SceneCache::new(&m).0;
    for (k, step) in steps.iter().enumerate() {
        let before = m.clone();
        step(&mut m);
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "step {k}");
        cache.update(&before);
        assert_eq!(cache.scene().digest(), Scene3d::build(&before).digest(), "step {k} undone");
        cache.update(&m);
    }
}
