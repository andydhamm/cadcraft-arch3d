//! Roof styles in 3D: closed solids, walls that follow the roof, and a scene cache that keeps up.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, Scene3d, SceneCache};
use cadcraft_doc::arch::{Parapet, RoofShape, RoofStyle};
use cadcraft_doc::{ArchModel, Level, Roof, Room, Wall};
use cadcraft_geom::{Vec2, Vec3};

/// The 10 x 8 m house of 0.2 m walls, 2.4 m high, with one room, under a roof of `shape`.
fn house(rise: f64, overhang: f64, shape: RoofShape) -> ArchModel {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ceiling_height: 2.4, ..Default::default() });
    let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 8.0), (0.0, 8.0)].map(|(x, y)| Vec2::new(x, y));
    for i in 0..4 {
        m.push_wall(Wall { height: 2.4, exterior: true, ..Wall::new(c[i], c[(i + 1) % 4], 0.2) });
    }
    let inner = [(0.1, 0.1), (9.9, 0.1), (9.9, 7.9), (0.1, 7.9)].map(|(x, y)| Vec2::new(x, y)).to_vec();
    m.push_room(Room { polygon: inner, ..Room::default() });
    let seed = Roof { pitch_rise: rise, overhang, thickness: 0.2, shape, ..Roof::default() };
    let roof = cadcraft_arch::roof::build_roof(&m, 0, &seed).unwrap_or_else(|e| panic!("{:?}: {e}", seed.shape));
    m.push_roof(roof);
    m
}

fn styles() -> Vec<ArchModel> {
    let shape = |style| RoofShape { style, ..Default::default() };
    let mut all: Vec<ArchModel> = RoofStyle::ALL.into_iter().map(|s| house(s.default_rise(), 0.3, shape(s))).collect();
    let parapet = Some(Parapet { height: 0.4, cap: 0.05 });
    all.push(house(6.0, 0.0, RoofShape { parapet, ..shape(RoofStyle::Flat) }));
    all.push(house(6.0, 0.0, RoofShape { rise: Some(4.1), ..shape(RoofStyle::Arched) }));
    all
}

/// The volume a closed mesh holds: negative when it is inside out.
fn volume(m: &Mesh) -> f64 {
    let o = m.positions[0].map(f64::from);
    let p = |i: u32| {
        let q = m.positions[i as usize].map(f64::from);
        [q[0] - o[0], q[1] - o[1], q[2] - o[2]]
    };
    let part = |t: &[u32]| {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    m.indices.chunks(3).map(part).sum::<f64>() / 6.0
}

fn part(s: &Scene3d, x: f64, y: f64, z: f64) -> Option<String> {
    s.probe(Vec3::new(x, y, z)).map(|h| h.part.to_string())
}

#[test]
fn every_style_is_closed_solids_turned_outwards() {
    for m in styles() {
        let style = m.roofs[0].shape.style;
        let scene = Scene3d::build(&m);
        let roof: Vec<&Mesh> = scene.meshes.iter().filter(|x| cadcraft_arch3d::probe::part_of(x) == "roof").collect();
        assert!(!roof.is_empty());
        for x in roof {
            assert!(x.is_manifold(), "{style:?}: {} is open", x.material);
            assert!(volume(x) > 0.0, "{style:?}: {} is inside out", x.material);
            assert_eq!(cadcraft_arch3d::object_key(x).kind, cadcraft_arch3d::ObjectKind::Roof, "{}", x.material);
        }
        assert!(scene.meshes.iter().filter(|x| x.material == "wall").all(Mesh::is_manifold), "{style:?}: a wall is open");
    }
}

/// Between the walls and the roof nothing is open: over each wall's outer face the wall goes up to the
/// roof's underside.
#[test]
fn walls_go_up_to_the_roof_in_every_style() {
    for mut m in styles() {
        // Without an overhang the board under the eave stands in front of the wall.
        m.roofs[0].fascia = false;
        let style = m.roofs[0].shape.style;
        let scene = Scene3d::build(&m);
        for i in 0..40 {
            let t = 0.137 + 0.2417 * f64::from(i);
            let (u, v) = (t, t * 0.8);
            // On the outer face, and 1 mm behind it.
            let faces = [((u, -0.1), (u, -0.099)), ((u, 8.1), (u, 8.099)), ((-0.1, v), (-0.099, v)), ((10.1, v), (10.099, v))];
            for ((x, y), (px, py)) in faces {
                let face = Vec2::new(x, y);
                let Some(under) = cadcraft_arch::ceiling::roof_underside_at(&m, 0, face) else { panic!("{style:?}: no roof over {face:?}") };
                assert_eq!(part(&scene, px, py, under - 0.02).as_deref(), Some("wall"), "{style:?} at {face:?} under {under}");
            }
        }
    }
}

#[test]
fn a_parapet_wears_the_wall_and_stands_level() {
    let mut m = house(6.0, 0.0, RoofShape { style: RoofStyle::Flat, parapet: Some(Parapet { height: 0.4, cap: 0.05 }), ..Default::default() });
    for w in &mut m.walls {
        w.finish = Some(cadcraft_doc::arch::Finish::Brick);
    }
    let scene = Scene3d::build(&m);
    let walls: Vec<&Mesh> = scene.meshes.iter().filter(|x| x.material.starts_with("wall-roof")).collect();
    assert_eq!(walls.len(), 4);
    let def = scene.materials.get(&walls[0].material).expect("the brick's definition");
    assert!(def.texture.as_ref().is_some_and(|t| scene.textures.contains_key(t)));
    // 2.4 to the top: the deck's high side, its thickness and 0.4; then the cap.
    let top = 2.4 + 0.02 * 7.8 + 0.2 * 1.0004f64.sqrt() + 0.4;
    for w in walls {
        let b = w.bounds();
        assert!((b.min[2] - 2.4).abs() < 1e-5 && (b.max[2] - top).abs() < 1e-5, "{b:?}");
    }
    assert_eq!(part(&scene, 5.0, 0.0, top + 0.02).as_deref(), Some("roof"));
    assert_eq!(part(&scene, 5.0, 0.0, top + 0.07), None);
}

#[test]
fn the_dutch_gable_closes_its_gap_with_a_wall() {
    let m = house(6.0, 0.0, RoofShape { style: RoofStyle::DutchGable, break_height: Some(1.0), ..Default::default() });
    let scene = Scene3d::build(&m);
    // The end slope stops at x = 8.1, 3.4 m up; the wall stands on that line up to the ridge.
    assert_eq!(part(&scene, 8.05, 3.9, 4.2).as_deref(), Some("roof"));
    assert_eq!(part(&scene, 8.15, 3.9, 4.2), None);
    let gablets: f64 = scene.meshes.iter().filter(|x| x.material == "wall-roof").map(volume).sum();
    assert!((gablets - 2.0 * 0.1 * 4.2 * 1.05 / 2.0).abs() < 1e-4, "{gablets}");
}

#[test]
fn a_vaulted_room_follows_the_arch() {
    let mut m = house(6.0, 0.0, RoofShape { style: RoofStyle::Arched, rise: Some(2.0), ..Default::default() });
    m.rooms[0].flat_ceiling = false;
    let scene = Scene3d::build(&m);
    let ceiling: Vec<[f32; 3]> = scene.meshes.iter().filter(|x| x.material == "ceiling").flat_map(|x| x.positions.clone()).collect();
    let high = ceiling.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
    assert!((high - 4.4).abs() < 0.03, "{high}");
}

#[test]
fn the_cache_equals_a_full_build_through_every_change_of_style() {
    let all = styles();
    let (mut cache, _) = SceneCache::new(&all[0]);
    for m in &all {
        let mut m = m.clone();
        for step in 0..3 {
            match step {
                1 => m.walls[1].finish = Some(cadcraft_doc::arch::Finish::Siding),
                2 => m.rooms[0].flat_ceiling = false,
                _ => {}
            }
            cache.update(&m);
            let full = Scene3d::build(&m);
            let names = |s: &Scene3d| s.meshes.iter().map(|x| (x.material.clone(), x.object)).collect::<Vec<_>>();
            assert_eq!(names(cache.scene()), names(&full), "{:?} step {step}", m.roofs[0].shape.style);
            assert_eq!(cache.scene().digest(), full.digest(), "{:?} step {step}", m.roofs[0].shape.style);
            assert!(cache.scene().materials == full.materials, "{:?} step {step}", m.roofs[0].shape.style);
        }
    }
}

/// Returns, rafter tails, gable timber and gutters hang under the roof: closed solids of the size asked for,
/// none of them inside the roof or the walls.
#[test]
fn trim_hangs_under_the_edges() {
    use cadcraft_doc::arch::{GableTrim, RoofTrim, TailEnd};
    let shape = RoofShape { style: RoofStyle::Gable, ..Default::default() };
    let with = |trim: RoofTrim| {
        let mut m = house(6.0, 0.5, shape.clone());
        m.roofs[0].trim = trim;
        Scene3d::build(&m)
    };
    let one = |s: &Scene3d, name: &str| {
        let found: Vec<&Mesh> = s.meshes.iter().filter(|x| x.material == name).collect();
        assert_eq!(found.len(), 1, "{name}");
        assert!(found[0].is_manifold() && volume(found[0]) > 0.0, "{name}");
        found[0].clone()
    };
    let plain = with(RoofTrim::default());
    assert!(!plain.meshes.iter().any(|x| x.material.starts_with("fascia-") && x.material != "fascia-rake"));

    // Tails every 0.6 m along both 11.2 m eaves, 0.5 m long, square to the slope 0.14 deep.
    let trim = RoofTrim { tails: 0.6, width: 0.1, depth: 0.14, ..Default::default() };
    let s = with(trim);
    let tails = one(&s, "fascia-tails");
    let each = 0.1 * 0.48 * 0.14 * 1.25f64.sqrt();
    assert!((volume(&tails) / each - 34.0).abs() < 1e-2, "{}", volume(&tails) / each);
    assert!(!s.meshes.iter().any(|x| matches!(x.material.as_str(), "fascia" | "soffit")), "the eaves are open");
    let taper = one(&with(RoofTrim { tail_end: TailEnd::Taper, ..trim }), "fascia-tails");
    assert!((volume(&taper) / volume(&tails) - 0.75).abs() < 1e-3);

    // A return turns 0.6 m onto each end of both gables, under the edge that is 0.5 wide.
    let returns = one(&with(RoofTrim { returns: 0.6, ..Default::default() }), "fascia-returns");
    let b = returns.bounds();
    // The eave's underside lies at 2.4 - 0.25 at the outline, the boards 0.1 lower.
    assert!((b.min[2] - 2.05).abs() < 1e-5 && (b.max[2] - 2.4).abs() < 1e-5, "{b:?}");
    let ends = returns.positions.iter().all(|p| p[0] < 0.0 || p[0] > 10.0);
    let feet = returns.positions.iter().all(|p| p[1] < 0.51 || p[1] > 7.49);
    assert!(ends && feet);

    // A truss in each peak, and beam ends up each slope.
    let truss = one(&with(RoofTrim { gable: GableTrim::Truss, ..Default::default() }), "fascia-timber");
    let top = 2.4 + 0.5 * 4.1;
    assert!((truss.bounds().max[2] - top).abs() < 1e-5 && truss.bounds().min[2] > 3.0);
    assert!(truss.positions.iter().all(|p| p[0] < -0.1 || p[0] > 10.1), "it stands clear of the wall");
    let beams = one(&with(RoofTrim { gable: GableTrim::Beams, beam_spacing: 1.0, ..Default::default() }), "fascia-timber");
    assert!(beams.bounds().max[2] < top && beams.bounds().min[2] > 2.2);

    let gutters = one(&with(RoofTrim { gutters: true, ..Default::default() }), "fascia-gutter");
    let g = gutters.bounds();
    // Against the face of the fascia, its top just under the edge of the covering.
    let cover = 2.15 + 0.18 * 1.25f64.sqrt();
    assert!((g.min[1] + 0.708).abs() < 1e-5 && (g.max[1] - 8.708).abs() < 1e-5 && (g.max[2] - (cover - 0.005)).abs() < 1e-5, "{g:?}");
}

/// The deck's low edge lies on the wall's inner face there: the wall under the parapet keeps its height.
#[test]
fn walls_stand_under_a_parapet_on_every_side() {
    let parapet = Some(Parapet { height: 0.4, cap: 0.05 });
    let s = Scene3d::build(&house(6.0, 0.0, RoofShape { style: RoofStyle::Flat, parapet, ..Default::default() }));
    let walls: Vec<&Mesh> = s.meshes.iter().filter(|x| x.material == "wall").collect();
    assert_eq!(walls.len(), 4);
    assert!(walls.iter().all(|w| w.bounds().min[2].abs() < 1e-6 && (w.bounds().max[2] - 2.4).abs() < 1e-5));
    // The four mitred walls fill the ring between the faces.
    let all: f64 = walls.iter().map(|w| volume(w)).sum();
    assert!((all - 2.4 * (10.2 * 8.2 - 9.8 * 7.8)).abs() < 1e-3, "{all}");
}

/// Whether a face of `m` that looks along `axis` (0 for x, 1 for y) covers `at` between `near` and `far` on that axis.
fn covers(m: &Mesh, axis: usize, (near, far): (f64, f64), at: Vec2) -> bool {
    m.indices.chunks(3).any(|t| {
        let p: Vec<[f64; 3]> = t.iter().map(|i| m.positions[*i as usize].map(f64::from)).collect();
        let level = p.iter().all(|q| q[axis] >= near && q[axis] <= far && (q[axis] - p[0][axis]).abs() < 1e-6);
        let ring: Vec<Vec2> = p.iter().map(|q| Vec2::new(q[1 - axis], q[2])).collect();
        level && cadcraft_geom::point_in_polygon(&ring, at)
    })
}

#[test]
fn a_cast_skin_goes_up_to_the_roof_in_every_style() {
    use cadcraft_doc::arch::{CastFace, CastForm};
    for (k, mut m) in styles().into_iter().enumerate() {
        let style = m.roofs[0].shape.style;
        let form = if k % 2 == 0 { CastForm::Smooth } else { CastForm::Boards };
        for (i, w) in m.walls.iter_mut().enumerate() {
            w.cast = Some(CastFace { form, joint: 0.0, tie_spacing: 0.0, ..Default::default() });
            // Drawn either way round.
            if (i + k) % 3 == 0 {
                std::mem::swap(&mut w.start, &mut w.end);
            }
        }
        let scene = Scene3d::build(&m);
        let skins: Vec<&Mesh> = scene.meshes.iter().filter(|x| x.material.starts_with("wall-cast")).collect();
        assert_eq!(skins.len(), 4, "{style:?}");
        for s in &skins {
            assert!(s.is_manifold() && volume(s) > 0.0, "{style:?}");
        }
        for i in 0..40 {
            let t = 0.137 + 0.2417 * f64::from(i);
            let (u, v) = (t, t * 0.8);
            for (axis, x, y, out) in [(1, u, -0.1, -1.0), (1, u, 8.1, 1.0), (0, -0.1, v, -1.0), (0, 10.1, v, 1.0)] {
                let under = cadcraft_arch::ceiling::roof_underside_at(&m, 0, Vec2::new(x, y)).unwrap();
                let (from, along) = if axis == 1 { (y, x) } else { (x, y) };
                let depth = [from + out * 0.004, from + out * 0.05];
                let depth = (depth[0].min(depth[1]), depth[0].max(depth[1]));
                let on = |z: f64| skins.iter().any(|s| covers(s, axis, depth, Vec2::new(along, z)));
                assert!(on(under - 0.02) && on(under * 0.71), "{style:?} at {x} {y} under {under}");
                assert!(!on(under + 0.02), "{style:?} at {x} {y}: it stands over the roof's underside at {under}");
            }
        }
        let mut cache = SceneCache::new(&m).0;
        m.walls[1].cast = None;
        cache.update(&m);
        assert_eq!(cache.scene().digest(), Scene3d::build(&m).digest(), "{style:?}");
    }
}
