//! Rooms whose floor is above or below their level's: the floor, the walls, doors and steps round it,
//! and the things standing on it.

use cadcraft_arch3d::pick::Bvh;
use cadcraft_arch3d::probe::part_of;
use cadcraft_arch3d::{Mesh, ObjectKind, Scene3d, SceneCache, object_key};
use cadcraft_doc::arch::{
    Cabinet, CabinetKind, ElectricalDevice, ElectricalKind, Fixture, Foundation, FoundationKind, Furnishing, Level, LightFixture, LightMount,
    MoldingKind, Opening, OpeningKind, Post, Room, RoomMolding, RoomType, Terrain, WallSide,
};
use cadcraft_doc::{ArchId, ArchModel, Wall};
use cadcraft_geom::{Vec2, Vec3};

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Vec2> {
    vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)]
}

/// Outer walls 0.2 thick on x = 0, x = 10, y = 0 and y = 4, 2.4 high.
fn shell() -> ArchModel {
    let mut m = ArchModel::default();
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (0.0, 4.0)];
    for i in 0..4 {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        m.push_wall(Wall { exterior: true, height: 2.4, ..Wall::new(Vec2::new(a.0, a.1), Vec2::new(b.0, b.1), 0.2) });
    }
    m
}

fn room(room_type: RoomType, polygon: Vec<Vec2>, floor_height: Option<f64>) -> Room {
    Room { room_type, polygon, floor_height, ..Default::default() }
}

/// A living room (room 0, its floor at `living`) and a kitchen (room 1) either side of a partition
/// (wall 4, x = 5, 0.1 thick) with a 0.9 x 2.0 m door (opening 0) at y = 2.
fn house(living: Option<f64>) -> ArchModel {
    let mut m = shell();
    let host = m.push_wall(Wall { height: 2.4, ..Wall::new(Vec2::new(5.0, 0.0), Vec2::new(5.0, 4.0), 0.1) });
    m.push_opening(Opening::new(host, 2.0, 0.9, 2.0, OpeningKind::Door));
    m.push_room(room(RoomType::Living, rect(0.1, 0.1, 4.95, 3.9), living));
    m.push_room(room(RoomType::Kitchen, rect(5.05, 0.1, 9.9, 3.9), None));
    m
}

/// The same two rooms with only a room divider between them.
fn open_plan(living: Option<f64>) -> ArchModel {
    let mut m = shell();
    m.push_wall(Wall { divider: true, ..Wall::new(Vec2::new(5.0, 0.1), Vec2::new(5.0, 3.9), 0.0) });
    m.push_room(room(RoomType::Living, rect(0.1, 0.1, 5.0, 3.9), living));
    m.push_room(room(RoomType::Kitchen, rect(5.0, 0.1, 9.9, 3.9), None));
    m
}

fn of(scene: &Scene3d, kind: ObjectKind, id: u32) -> Vec<&Mesh> {
    scene.meshes.iter().filter(|m| object_key(m).kind == kind && m.object == ArchId(id)).collect()
}

fn part<'a>(meshes: &[&'a Mesh], name: &str) -> Vec<&'a Mesh> {
    meshes.iter().copied().filter(|m| part_of(m) == name).collect()
}

fn z_range<'a>(meshes: impl IntoIterator<Item = &'a Mesh>) -> (f64, f64) {
    let zs = meshes.into_iter().flat_map(|m| m.positions.iter().map(|p| f64::from(p[2])));
    zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)))
}

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
}

/// The part at a point.
fn at(scene: &Scene3d, x: f64, y: f64, z: f64) -> Option<String> {
    scene.probe(Vec3::new(x, y, z)).map(|h| h.part)
}

#[test]
fn a_floor_is_built_at_its_height() {
    for (h, want) in [(-0.4, (-0.7, -0.4)), (0.2, (-0.3, 0.2)), (0.0, (-0.3, 0.0))] {
        let scene = Scene3d::build(&house(Some(h)));
        let floors = |r| part(&of(&scene, ObjectKind::Room, r), "floor");
        assert_eq!(floors(0).len(), 1);
        assert!(close(z_range(floors(0)), want), "{h}: {:?}", z_range(floors(0)));
        assert!(close(z_range(floors(1)), (-0.3, 0.0)), "the kitchen stays");
        assert!(floors(0).iter().all(|m| m.is_manifold() && m.level_elevation == 0.0), "still a floor of its level");
        // The ceiling is measured from the level's floor, so it stays.
        assert!(close(z_range(part(&of(&scene, ObjectKind::Room, 0), "ceiling")), (2.38, 2.4)));
    }
}

#[test]
fn no_floor_height_builds_the_same_scene() {
    assert_eq!(Scene3d::build(&house(None)).digest(), Scene3d::build(&house(Some(0.0))).digest());
    // Neither do rooms that take none.
    for t in [RoomType::Porch, RoomType::Deck, RoomType::OpenBelow] {
        let (mut level, mut sunk) = (house(None), house(Some(-0.4)));
        level.rooms[0].room_type = t;
        sunk.rooms[0].room_type = t;
        assert_eq!(Scene3d::build(&level).digest(), Scene3d::build(&sunk).digest(), "{t:?}");
    }
}

#[test]
fn walls_reach_down_to_a_sunken_floor_and_only_beside_it() {
    let scene = Scene3d::build(&house(Some(-0.4)));
    for w in [0, 2, 3, 4] {
        let wall = of(&scene, ObjectKind::Wall, w);
        assert!(close(z_range(wall.iter().copied()), (-0.4, 2.4)), "w{w}: {:?}", z_range(wall));
    }
    assert!(close(z_range(of(&scene, ObjectKind::Wall, 1)), (0.0, 2.4)), "the kitchen's wall stays");
    assert!(scene.meshes.iter().filter(|m| part_of(m) == "wall").all(Mesh::is_manifold));
    // The south wall goes down beside the living room and not beside the kitchen.
    assert_eq!(at(&scene, 2.0, 0.0, -0.2).as_deref(), Some("wall"));
    assert_eq!(at(&scene, 7.0, 0.0, -0.2), None);
    // A raised floor closes against the walls, which stay.
    let scene = Scene3d::build(&house(Some(0.3)));
    assert!(close(z_range(of(&scene, ObjectKind::Wall, 0)), (0.0, 2.4)));
    assert_eq!(at(&scene, 0.101, 2.0, 0.15).as_deref(), Some("floor"));
    assert_eq!(at(&scene, 0.099, 2.0, 0.15).as_deref(), Some("wall"));
}

#[test]
fn a_doorway_between_two_heights_has_a_step_face() {
    // Sunken: the door stands on the kitchen floor, and the wall under it is the step.
    let scene = Scene3d::build(&house(Some(-0.4)));
    let door = of(&scene, ObjectKind::Opening, 0);
    assert!(z_range(door.iter().copied()).0.abs() < 1e-5, "{:?}", z_range(door));
    for z in [-0.35, -0.2, -0.02] {
        assert_eq!(at(&scene, 5.0, 2.0, z).as_deref(), Some("wall"), "{z}");
    }
    let partition = of(&scene, ObjectKind::Wall, 4);
    let in_wall = |z: f64| partition.iter().any(|m| cadcraft_arch3d::probe::probe_mesh(m, Vec3::new(5.0, 2.3, z)));
    assert!(in_wall(-0.1) && !in_wall(0.1) && !in_wall(1.9) && in_wall(2.2), "the doorway is open above the step");
    // Raised: the door stands on the higher living room floor.
    let scene = Scene3d::build(&house(Some(0.2)));
    assert!((z_range(of(&scene, ObjectKind::Opening, 0)).0 - 0.2).abs() < 1e-5);
    assert_eq!(at(&scene, 5.0, 2.0, 0.1).as_deref(), Some("wall"));
    // Both down: the door goes down with them, and the wall is open to the lower floor.
    let mut m = house(Some(-0.4));
    m.rooms[1].floor_height = Some(-0.4);
    let scene = Scene3d::build(&m);
    assert!((z_range(of(&scene, ObjectKind::Opening, 0)).0 + 0.4).abs() < 1e-5);
    let partition = of(&scene, ObjectKind::Wall, 4);
    let in_wall = |z: f64| partition.iter().any(|m| cadcraft_arch3d::probe::probe_mesh(m, Vec3::new(5.0, 2.3, z)));
    assert!(!in_wall(-0.3) && !in_wall(1.5) && in_wall(1.8), "head at 1.6 plus its allowance");
    assert!(partition.iter().all(|m| m.is_manifold()));
}

/// Rays from inside the living room, level, slanted and downwards, that leave the house: through a gap in the
/// floor, the walls or a step.
fn leaks(m: &ArchModel, eye_heights: &[f64]) -> Vec<String> {
    let scene = Scene3d::build(m);
    let bvh = Bvh::build(&scene);
    let mut out = Vec::new();
    for &z in eye_heights {
        for (x, y) in [(2.5, 2.0), (0.4, 0.4), (4.6, 3.6), (4.6, 0.4)] {
            for i in 0..720 {
                let a = f64::from(i).to_radians() / 2.0 + 0.001;
                for slope in [0.0, -0.07, -0.21, -0.5, -1.3] {
                    let d = Vec3::new(a.cos(), a.sin(), slope).normalized();
                    if bvh.ray(Vec3::new(x, y, z), d, 1e3).is_none() {
                        out.push(format!("from ({x}, {y}, {z}) towards ({:.3}, {:.3}, {:.3})", d.x, d.y, d.z));
                    }
                }
            }
        }
    }
    out
}

#[test]
fn nothing_is_seen_through_the_edges_of_a_floor() {
    for (h, eyes) in [(-0.4, [-0.38, -0.2, -0.01]), (-1.0, [-0.95, -0.5, -0.2]), (0.2, [0.22, 0.3, 0.6]), (0.6, [0.62, 0.8, 1.2])] {
        for m in [open_plan(Some(h)), house(Some(h))] {
            let l = leaks(&m, &eyes);
            assert!(l.is_empty(), "floor at {h}: {} rays, {}", l.len(), l[0]);
        }
        let mut other = open_plan(None);
        other.rooms[1].floor_height = Some(h);
        let l = leaks(&other, &[0.02, 0.3, 1.0]);
        assert!(l.is_empty(), "beside a floor at {h}: {} rays, {}", l.len(), l[0]);
    }
}

#[test]
fn a_deep_step_with_no_wall_is_closed_to_the_lower_floor() {
    let scene = Scene3d::build(&open_plan(Some(-1.0)));
    let face = of(&scene, ObjectKind::Room, 1);
    for z in [-0.1, -0.35, -0.9] {
        assert!(face.iter().any(|m| cadcraft_arch3d::probe::probe_mesh(m, Vec3::new(5.05, 2.0, z))), "{z}");
    }
    assert!(part(&face, "floor").iter().all(|m| m.is_manifold()));
    assert_eq!(scene.floors, 2);
}

fn furnish(m: &mut ArchModel, x: f64) {
    m.push_furnishing(Furnishing { at: [x, 2.0], size: [0.8, 0.8, 0.9], ..Default::default() });
    m.push_cabinet(Cabinet {
        kind: CabinetKind::Base,
        position: Vec2::new(x, 3.9),
        rotation: 180.0,
        width: 0.6,
        depth: 0.6,
        height: 0.87,
        counter: true,
        counter_thickness: 0.04,
        ..Default::default()
    });
    m.push_fixture(Fixture { position: Vec2::new(x + 1.0, 3.9), rotation: 180.0, width: 0.4, depth: 0.7, height: 0.75, ..Default::default() });
    m.push_post(Post { at: Vec2::new(x, 1.0), height: 2.4, ..Default::default() });
    m.push_electrical(ElectricalDevice {
        kind: ElectricalKind::Duplex,
        wall: ArchId(0),
        side: WallSide::Left,
        offset: x,
        height: 0.3,
        ..Default::default()
    });
    let id = ArchId(m.lights.len() as u32);
    m.lights.push(LightFixture { mount: LightMount::Floor, height: Some(1.5), ..LightFixture::new(id, "Floor lamp", Vec2::new(x, 1.5)) });
}

#[test]
fn things_stand_on_the_floor_of_their_room() {
    let bottoms = |h: f64| {
        let mut m = house(Some(h));
        furnish(&mut m, 2.0);
        furnish(&mut m, 7.0);
        let scene = Scene3d::build(&m);
        let low = |kind, id| z_range(of(&scene, kind, id)).0;
        let post = z_range(of(&scene, ObjectKind::Post, 0));
        let lights: Vec<f64> = scene.lights.iter().map(|l| l.position.z).collect();
        let boxes: Vec<f64> = scene.furnishing_boxes.iter().map(|b| b.z[0]).collect();
        let kinds = [ObjectKind::Furnishing, ObjectKind::Cabinet, ObjectKind::Fixture];
        let sunk: Vec<f64> = kinds.iter().map(|k| low(*k, 0)).collect();
        let level: Vec<f64> = kinds.iter().map(|k| low(*k, 1)).collect();
        let plates = [low(ObjectKind::Electrical, 0), low(ObjectKind::Electrical, 1)];
        let counter = z_range(part(&of(&scene, ObjectKind::Cabinet, 0), "counter")).1;
        (sunk, level, post, lights, boxes, plates, counter)
    };
    for h in [-0.4, 0.25] {
        let (moved, level, post, lights, boxes, plates, counter) = bottoms(h);
        assert!(moved.iter().all(|z| (z - h).abs() < 1e-5), "{h}: {moved:?}");
        assert!(level.iter().all(|z| z.abs() < 1e-5), "{h}: {level:?}");
        // A post keeps its top under whatever it carries.
        assert!(close(post, (h, 2.4)), "{post:?}");
        assert!((lights[0] - 1.5 - h).abs() < 1e-9 && (lights[1] - 1.5).abs() < 1e-9, "{lights:?}");
        assert!((boxes[0] - h).abs() < 1e-9 && boxes[1].abs() < 1e-9, "{boxes:?}");
        assert!((plates[0] - plates[1] - h).abs() < 1e-5, "{plates:?}");
        assert!((counter - 0.91 - h).abs() < 1e-5, "{counter}");
    }
}

#[test]
fn base_molding_runs_on_the_floor_and_crown_stays() {
    let mut m = house(Some(-0.4));
    for kind in [MoldingKind::Base, MoldingKind::Crown] {
        let profile = cadcraft_arch::molding_profile::default_profile(kind);
        m.rooms[0].moldings.push(RoomMolding { kind, profile, ..Default::default() });
    }
    let z = |m: &ArchModel, name: &str| {
        let scene = Scene3d::build(m);
        z_range(scene.meshes.iter().filter(|x| x.material.starts_with(name)))
    };
    let (base, crown) = (z(&m, "molding-room-base"), z(&m, "molding-room-crown"));
    assert!((base.0 + 0.4).abs() < 1e-5, "{base:?}");
    // Under the doorway the molding runs on across the face of the step.
    let scene = Scene3d::build(&m);
    assert_eq!(at(&scene, 4.945, 2.0, -0.38).as_deref(), Some("molding"));
    m.rooms[0].floor_height = None;
    assert!((z(&m, "molding-room-base").0).abs() < 1e-5);
    assert!(close(crown, z(&m, "molding-room-crown")), "{crown:?}");
}

/// The house on an upper level over one large room.
fn two_storeys(living: Option<f64>) -> ArchModel {
    let mut m = house(living);
    m.walls.iter_mut().for_each(|w| w.base_level = 1);
    m.rooms.iter_mut().for_each(|r| r.level = 1);
    m.levels.push(Level { index: 1, elevation: 2.7, ..Default::default() });
    let lower: Vec<Wall> = m.walls.iter().take(4).map(|w| Wall { base_level: 0, ..w.clone() }).collect();
    for w in lower {
        m.push_wall(w);
    }
    m.push_room(room(RoomType::Family, rect(0.1, 0.1, 9.9, 3.9), None));
    m
}

#[test]
fn a_sunken_floor_hangs_into_the_room_below_as_a_closed_box() {
    let m = two_storeys(Some(-0.4));
    let scene = Scene3d::build(&m);
    // The lower ceiling goes down to the underside of the sunken floor, 2.7 - 0.4 - 0.3.
    let ceiling = part(&of(&scene, ObjectKind::Room, 2), "ceiling");
    assert!(close(z_range(ceiling.iter().copied()), (1.98, 2.4)), "{:?}", z_range(ceiling));
    // The upper walls close its sides, and the lower walls stop under it.
    assert!((z_range(of(&scene, ObjectKind::Wall, 4)).0 - 2.0).abs() < 1e-5);
    let lower_south = of(&scene, ObjectKind::Wall, 5);
    let solid = |x: f64, z: f64| lower_south.iter().any(|w| cadcraft_arch3d::probe::probe_mesh(w, Vec3::new(x, 0.0, z)));
    assert!(solid(2.0, 1.95) && !solid(2.0, 2.05) && solid(7.0, 2.35));
    // No two walls fill one place.
    for z in [1.9, 2.1, 2.2, 2.35, 2.5] {
        for (x, y) in [(2.0, 0.0), (7.0, 0.0), (0.0, 2.0), (5.0, 1.0), (4.0, 4.0)] {
            let p = Vec3::new(x, y, z);
            let walls = scene.meshes.iter().filter(|m| part_of(m) == "wall" && cadcraft_arch3d::probe::probe_mesh(m, p)).count();
            assert!(walls <= 1, "{walls} walls at ({x}, {y}, {z})");
        }
    }
    // Inside the sunken room, just over its floor, there is only air.
    assert_eq!(at(&scene, 2.0, 2.0, 2.35), None);
}

#[test]
fn an_incremental_rebuild_after_a_floor_edit_equals_a_full_one() {
    let mut m = two_storeys(None);
    furnish(&mut m, 2.0);
    for f in &mut m.furnishings {
        f.level = 1;
    }
    m.push_foundation(Foundation { kind: FoundationKind::Stem, level: 0, ..Default::default() });
    m.terrain = Some(Terrain::default());
    let mut cache = SceneCache::new(&m).0;
    for h in [Some(-0.4), Some(-0.2), Some(0.3), None] {
        m.rooms[0].floor_height = h;
        let stats = cache.update(&m);
        assert!(stats.incremental && stats.rebuilt > 0, "{h:?}: {stats:?}");
        let full = Scene3d::build(&m);
        assert_eq!(cache.scene().digest(), full.digest(), "{h:?}");
        assert_eq!(cache.scene().furnishing_boxes, full.furnishing_boxes, "{h:?}");
    }
    // Only what the floor touches is made again: not the far lower wall, nor the kitchen.
    m.rooms[0].floor_height = Some(-0.4);
    let before = cache.update(&m);
    assert!(before.rebuilt < before.objects, "{before:?}");
}

#[test]
fn the_foundation_and_the_ground_make_room_for_a_sunken_floor() {
    for kind in [FoundationKind::Stem, FoundationKind::Slab] {
        let mut m = house(Some(-0.5));
        m.push_foundation(Foundation { kind, level: 0, ..Default::default() });
        m.terrain = Some(Terrain { boundary: rect(-10.0, -10.0, 20.0, 15.0), ..Default::default() });
        let scene = Scene3d::build(&m);
        for z in [-0.45, -0.2, 0.1] {
            assert_eq!(at(&scene, 2.0, 2.0, z), None, "{kind:?}: air over the sunken floor at {z}");
            assert_eq!(at(&scene, 0.0, 2.0, z).as_deref(), Some("wall"), "{kind:?}: {z}");
        }
        assert!(matches!(at(&scene, 2.0, 2.0, -0.55).as_deref(), Some("floor" | "slab")));
        // The wall and the foundation under it never share a place.
        let both = |z: f64| {
            let p = Vec3::new(0.0, 2.0, z);
            scene
                .meshes
                .iter()
                .filter(|m| matches!(part_of(m), "wall" | "foundation" | "footing") && cadcraft_arch3d::probe::probe_mesh(m, p))
                .count()
        };
        for z in [-0.45, -0.52, -0.55, -0.7] {
            assert_eq!(both(z), 1, "{kind:?}: {z}");
        }
    }
}

/// Every mesh that names a level names its own, whatever floor it stands on: overviews, interior views and
/// picking go by it.
#[test]
fn everything_in_a_room_with_its_own_floor_is_still_on_its_level() {
    for h in [-0.4, 0.3] {
        let mut m = house(Some(h));
        m.openings[0].hardware = Some(cadcraft_doc::arch::DoorHardware::default());
        for kind in [cadcraft_doc::arch::FixtureKind::UtilitySink, cadcraft_doc::arch::FixtureKind::TubFiller] {
            m.push_fixture(Fixture { kind, position: Vec2::new(2.0, 0.1), width: 0.5, depth: 0.5, height: 0.9, ..Default::default() });
        }
        m.push_railing(cadcraft_doc::arch::Railing { path: vec![Vec2::new(1.0, 2.0), Vec2::new(3.0, 2.0)], ..Default::default() });
        let scene = Scene3d::build(&m);
        for (kind, id) in [(ObjectKind::Fixture, 0), (ObjectKind::Fixture, 1), (ObjectKind::Railing, 0), (ObjectKind::Opening, 0)] {
            assert!(!of(&scene, kind, id).is_empty(), "{kind:?} {id} is built");
        }
        for mesh in &scene.meshes {
            assert!(!mesh.level_elevation.is_finite() || mesh.level_elevation.abs() < 1e-9, "{h}: {} is on {}", mesh.material, mesh.level_elevation);
        }
    }
}

/// A room drawn a little inside its walls, and an outside door on its sunken floor: the way through is open.
#[test]
fn a_sunken_doorway_is_open_when_the_room_stops_short_of_the_wall() {
    for (gap, retaining) in [(0.0, false), (0.01, false), (0.04, false), (0.0, true)] {
        let mut m = shell();
        m.walls[0].retaining = retaining;
        m.push_opening(Opening::new(ArchId(0), 3.0, 0.9, 2.0, OpeningKind::CasedOpening));
        let g = 0.1 + gap;
        m.push_room(room(RoomType::Living, rect(g, g, 10.0 - g, 4.0 - g), Some(-0.4)));
        let scene = Scene3d::build(&m);
        for z in [-0.35, -0.1, 0.1, 1.0] {
            let hit = scene.meshes.iter().any(|x| part_of(x) == "wall" && cadcraft_arch3d::probe::probe_mesh(x, Vec3::new(3.0, 0.0, z)));
            assert!(!hit, "gap {gap}, retaining {retaining}: a wall across the doorway at {z}");
        }
    }
}

/// Walls below with no room between them still stop at the sunken floor's underside, and the walls above
/// reach down to them.
#[test]
fn the_walls_of_two_storeys_meet_at_a_sunken_floor_with_or_without_a_room_below() {
    for rooms_below in [true, false] {
        let mut m = two_storeys(Some(-0.4));
        if !rooms_below {
            m.rooms.retain(|r| r.level != 0);
        }
        let scene = Scene3d::build(&m);
        for z in [2.0, 2.05, 2.1, 2.2, 2.3, 2.5, 2.8, 3.2] {
            assert_eq!(at(&scene, 2.0, 0.0, z).as_deref(), Some("wall"), "rooms below: {rooms_below}, z {z}");
        }
    }
}
