//! A picture on the ground: flat from above, in metres, running on over slopes, paths' edges and out
//! to the horizon.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::{Mesh, Scene3d, SceneCache};
use cadcraft_doc::arch::{ArchModel, ImageRgba, MaterialRef, MaterialSpec, ModifierKind, Paint, PathKind, Terrain, TerrainModifier};
use cadcraft_geom::{Vec2, Vec3};

const TERRAIN: &str = "terrain/t0";
const PATH: &str = "terrain/tm1";

fn paint(id: &str) -> Paint {
    Paint { material: Some(MaterialRef::Item(id.into())), ..Default::default() }
}

/// An 80 m site with its corner at `at`, a slope, a hill and a driveway, and the materials `grass` and
/// `stone`; nothing is painted.
fn site(at: [f64; 2]) -> ArchModel {
    let p = |x: f64, y: f64| Vec2::new(at[0] + x, at[1] + y);
    let mut m = ArchModel::default();
    for id in ["grass", "stone"] {
        m.images.insert(id.into(), ImageRgba::new(2, 2, [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]].concat()));
        m.materials.insert(id.into(), MaterialSpec { class: "other".into(), texture: Some(id.into()), ..Default::default() });
    }
    let hill = ModifierKind::Hill { center: p(20.0, 60.0), height: 3.0, radius: 10.0 };
    let drive = vec![p(50.0, 10.0), p(54.0, 10.0), p(54.0, 40.0), p(50.0, 40.0)];
    let path = ModifierKind::Path { kind: PathKind::Driveway, polygon: drive, thickness: 0.1, material: "concrete".into() };
    m.terrain = Some(Terrain {
        boundary: vec![p(0.0, 0.0), p(80.0, 0.0), p(80.0, 80.0), p(0.0, 80.0)],
        points: [[0.0, 0.0, 0.0], [80.0, 0.0, 0.0], [80.0, 80.0, 6.0], [0.0, 80.0, 6.0]].map(|[x, y, z]| Vec3::new(p(x, y).x, p(x, y).y, z)).to_vec(),
        modifiers: vec![TerrainModifier { id: 0, kind: hill }, TerrainModifier { id: 1, kind: path }],
        next_modifier_id: 2,
        ..Default::default()
    });
    m
}

fn painted(at: [f64; 2]) -> ArchModel {
    let mut m = site(at);
    m.paints.insert(TERRAIN.into(), paint("grass"));
    m.paints.insert(PATH.into(), paint("stone"));
    m
}

fn mesh<'a>(scene: &'a Scene3d, key: &str) -> &'a Mesh {
    scene.meshes.iter().find(|m| m.material == format!("paint:{key}")).unwrap_or_else(|| panic!("{key} is drawn"))
}

/// Every triangle of `m` as its corners' positions, UVs and the rise of its normal.
fn triangles(m: &Mesh) -> Vec<([[f64; 3]; 3], [[f64; 2]; 3], f64)> {
    let at = |i: u32| m.positions[i as usize].map(f64::from);
    let uv = |i: u32| m.uvs[i as usize].map(f64::from);
    m.indices
        .chunks_exact(3)
        .map(|t| ([at(t[0]), at(t[1]), at(t[2])], [uv(t[0]), uv(t[1]), uv(t[2])], f64::from(m.normals[t[0] as usize][2])))
        .collect()
}

/// How far `x` is from a whole number.
fn off_whole(x: f64) -> f64 {
    (x - x.round()).abs()
}

#[test]
fn the_picture_lies_flat_in_plan_metres_on_slopes_paths_and_the_horizon() {
    let scene = Scene3d::build(&painted([0.0, 0.0]));
    let horizon = scene.horizon.as_ref().unwrap();
    assert_eq!(horizon.material, "paint:terrain/t0");
    for m in [mesh(&scene, TERRAIN), mesh(&scene, PATH), horizon] {
        let mut tops = 0;
        for (p, uv, up) in triangles(m) {
            if up <= 0.25 {
                continue;
            }
            tops += 1;
            for k in 0..3 {
                // One repeat a metre: u is x and v runs down the page, from the same start everywhere.
                assert!((uv[k][0] - p[k][0]).abs() < 1e-2 && (uv[k][1] + p[k][1]).abs() < 1e-2, "{}: {:?} at {:?}", m.material, uv[k], p[k]);
            }
        }
        assert!(tops > 0, "{} has a top", m.material);
    }
}

#[test]
fn the_sides_of_the_ground_do_not_smear() {
    let scene = Scene3d::build(&painted([0.0, 0.0]));
    for key in [TERRAIN, PATH] {
        let mut sides = 0;
        for (p, uv, up) in triangles(mesh(&scene, key)) {
            if up.abs() > 1e-3 {
                continue;
            }
            sides += 1;
            for k in 0..3 {
                let j = (k + 1) % 3;
                let long = (0..3).map(|c| (p[j][c] - p[k][c]).powi(2)).sum::<f64>().sqrt();
                let wide = (uv[j][0] - uv[k][0]).hypot(uv[j][1] - uv[k][1]);
                assert!((long - wide).abs() < 1e-3 * long.max(1.0), "{key}: {long} m is {wide} of the picture");
                assert!((uv[k][1] + p[k][2]).abs() < 1e-3, "{key}: the picture stands up");
            }
        }
        assert!(sides > 0, "{key} has sides");
    }
}

#[test]
fn far_from_the_origin_the_picture_keeps_its_place_and_its_uvs_stay_small() {
    // Steps of 7 and 11 m: the start must not depend on where in the repeat the corner lies.
    let at = [500_007.0, 5_600_011.0];
    let mut model = painted(at);
    model.materials.get_mut("grass").unwrap().size = [3.0, 3.0];
    let scene = Scene3d::build(&model);
    let horizon = scene.horizon.as_ref().unwrap();
    let ground = mesh(&scene, TERRAIN);
    let tile = scene.materials["paint:terrain/t0"].tile;
    assert_eq!(tile, [3.0, 3.0]);
    assert!(ground.uvs.iter().flatten().all(|c| c.abs() < 100.0), "small enough for a repeat to keep its texels");
    for m in [ground, horizon] {
        for (p, uv, up) in triangles(m) {
            if up <= 0.25 {
                continue;
            }
            for k in 0..3 {
                let repeats = [(uv[k][0] - p[k][0]) / 3.0, (uv[k][1] + p[k][1]) / 3.0];
                assert!(repeats.iter().all(|r| off_whole(*r) < 2e-3), "{}: {repeats:?}", m.material);
            }
        }
    }
}

#[test]
fn a_painted_horizon_is_finely_cut_beside_the_site_and_covers_as_much() {
    let area = |m: &Mesh| -> f64 {
        let tops = triangles(m).into_iter().filter(|t| t.2 > 0.9);
        tops.map(|(p, ..)| ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1])).abs() / 2.0).sum()
    };
    let (plain, with) = (Scene3d::build(&site([0.0, 0.0])).horizon.unwrap(), Scene3d::build(&painted([0.0, 0.0])).horizon.unwrap());
    assert!((area(&plain) / area(&with) - 1.0).abs() < 1e-6, "{} {}", area(&plain), area(&with));
    let beside = triangles(&with).into_iter().filter(|t| t.2 > 0.9 && t.0.iter().all(|p| p[0].abs() <= 121.0 && p[1].abs() <= 121.0)).count();
    assert!(beside >= 4, "{beside} triangles are near the site");
    // Upright faces only where the site cuts the plane open, and at its far end.
    let sides = triangles(&with).into_iter().filter(|t| t.2.abs() < 0.1).filter(|t| t.0.iter().all(|p| p[0].abs() < 5000.0 && p[1].abs() < 5000.0));
    assert!(sides.clone().count() >= 8 && sides.flat_map(|t| t.0).all(|p| p[..2].iter().all(|c| (0.0..=80.0).contains(c))));
}

#[test]
fn unpainted_ground_is_as_it_was_and_a_paint_of_something_else_does_not_touch_it() {
    let plain = Scene3d::build(&site([0.0, 0.0]));
    let mut other = site([0.0, 0.0]);
    other.paints.insert("wall/w9/left".into(), paint("grass"));
    let other = Scene3d::build(&other);
    assert_eq!(plain.digest(), other.digest());
    assert!(plain.meshes.iter().any(|m| m.material == "terrain") && plain.meshes.iter().any(|m| m.material == "path-driveway-concrete"));
    assert_eq!(plain.horizon.as_ref().unwrap().material, "terrain");
    let site = site([0.0, 0.0]);
    let with = Scene3d::build(&painted([0.0, 0.0]));
    assert_eq!((plain.terrain, plain.paths), (with.terrain, with.paths), "a painted ground is counted as ground");
    // A tint alone keeps the ground's own colour under it.
    let mut tinted = site;
    tinted.paints.insert(TERRAIN.into(), Paint { tint: Some([255, 255, 255]), ..Default::default() });
    let def = &Scene3d::build(&tinted).materials["paint:terrain/t0"];
    assert_eq!((def.base_color, def.roughness), ([0.33, 0.45, 0.22, 1.0], 0.95));
}

#[test]
fn a_painted_ground_is_named_as_the_ground_when_probed() {
    use cadcraft_arch3d::probe::{arch_kind, mesh_label, part_of};
    let (plain, with) = (Scene3d::build(&site([0.0, 0.0])), Scene3d::build(&painted([0.0, 0.0])));
    let plain_mesh = |name: &str| plain.meshes.iter().find(|m| m.material == name).unwrap();
    for (key, was) in [(TERRAIN, "terrain"), (PATH, "path-driveway-concrete")] {
        let (a, b) = (plain_mesh(was), mesh(&with, key));
        assert_eq!((part_of(a), mesh_label(a), arch_kind(a)), (part_of(b), mesh_label(b), arch_kind(b)), "{key}");
        let kind = cadcraft_arch3d::incremental::object_kind_of;
        assert_eq!(kind(a), kind(b), "{key}");
    }
}

#[test]
fn a_cached_scene_follows_the_ground() {
    let text = |s: &Scene3d| {
        let mut all: Vec<String> = s.meshes.iter().map(|m| format!("{m:?}")).collect();
        all.sort_unstable();
        (all, format!("{:?}", s.horizon), format!("{:?}", s.materials), s.digest(), s.terrain, s.paths)
    };
    let mut model = site([0.0, 0.0]);
    let (mut cache, _) = SceneCache::new(&model);
    let mut step = |what: &str, change: &dyn Fn(&mut ArchModel)| {
        change(&mut model);
        cache.update(&model);
        assert!(text(cache.scene()) == text(&Scene3d::build(&model)), "after: {what}");
    };
    step("painting the terrain", &|m| drop(m.paints.insert(TERRAIN.into(), paint("grass"))));
    step("painting the path", &|m| drop(m.paints.insert(PATH.into(), paint("stone"))));
    step("another material", &|m| drop(m.paints.insert(TERRAIN.into(), paint("stone"))));
    step("another picture", &|m| m.materials.get_mut("stone").unwrap().texture = Some("grass".into()));
    step("another size of the picture", &|m| m.materials.get_mut("stone").unwrap().size = [3.0, 2.0]);
    step("a moved corner", &|m| m.terrain.as_mut().unwrap().boundary[0] = Vec2::new(-7.0, -5.0));
    step("a higher hill", &|m| {
        m.terrain.as_mut().unwrap().modifiers[0].kind = ModifierKind::Hill { center: Vec2::new(20.0, 60.0), height: 4.0, radius: 9.0 };
    });
    step("no picture", &|m| m.materials.get_mut("stone").unwrap().texture = None);
    step("no path", &|m| {
        m.terrain.as_mut().unwrap().modifiers.pop();
        m.prune_ground_paint();
    });
    step("no terrain", &|m| {
        m.terrain = None;
        m.prune_ground_paint();
        assert!(m.paints.is_empty());
    });
}

/// Where two paths cross, only the later one is there, whatever their thickness: no two faces share a place.
#[test]
fn a_later_path_covers_an_earlier_one() {
    let ring = |x0: f64, y0: f64, x1: f64, y1: f64| vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)];
    for (first, second) in [(0.1, 0.1), (0.1, 0.05), (0.05, 0.1)] {
        let mut m = site([0.0, 0.0]);
        let path = |id, polygon, thickness| TerrainModifier {
            id,
            kind: ModifierKind::Path { kind: PathKind::Sidewalk, polygon, thickness, material: "concrete".into() },
        };
        let t = m.terrain.as_mut().unwrap();
        t.modifiers = vec![path(0, ring(10.0, 20.0, 40.0, 24.0), first), path(1, ring(20.0, 10.0, 24.0, 40.0), second)];
        let scene = Scene3d::build(&m);
        // The area of the tops inside the plan rectangle, seen from above.
        let top = |id: u32, inside: [f64; 4]| -> f64 {
            let path = scene.meshes.iter().filter(|m| m.material.starts_with("path-") && m.object.0 == id);
            let middle = |p: &[[f64; 3]; 3], c: usize| (p[0][c] + p[1][c] + p[2][c]) / 3.0;
            let within = |p: &[[f64; 3]; 3]| (inside[0]..inside[2]).contains(&middle(p, 0)) && (inside[1]..inside[3]).contains(&middle(p, 1));
            let area = |p: [[f64; 3]; 3]| ((p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1])).abs() / 2.0;
            path.flat_map(triangles).filter(|t| t.2 > 0.5 && within(&t.0)).map(|t| area(t.0)).sum()
        };
        let crossing = [20.0, 20.0, 24.0, 24.0];
        assert!(top(0, crossing) < 1e-6, "{first} {second}: the earlier path stops at the crossing: {}", top(0, crossing));
        assert!((top(1, crossing) - 16.0).abs() < 1e-3, "{first} {second}: the later one lies there: {}", top(1, crossing));
        assert!((top(0, [0.0, 0.0, 80.0, 80.0]) - (120.0 - 16.0)).abs() < 1e-3, "{first} {second}: the rest of it stays");
        // Each is still a closed solid.
        for id in [0, 1] {
            let path = scene.meshes.iter().find(|m| m.material.starts_with("path-") && m.object.0 == id).unwrap();
            let mut edges = std::collections::HashMap::new();
            let at = |i: u32| path.positions[i as usize].map(f32::to_bits);
            for t in path.indices.chunks_exact(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    *edges.entry((at(a), at(b))).or_insert(0i32) += 1;
                    *edges.entry((at(b), at(a))).or_insert(0i32) -= 1;
                }
            }
            assert!(edges.values().all(|n| *n == 0), "{first} {second}: path {id} is closed");
        }
    }
}
