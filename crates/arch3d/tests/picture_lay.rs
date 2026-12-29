//! Which way a picture lies on every kind of painted surface: read from the front it is not
//! mirrored, and on anything upright its top is up.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::Scene3d;
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::curve::WallCurve;
use cadcraft_doc::arch::{
    ArchModel, Cabinet, CabinetKind, CabinetMolding, Construction, Countertop, Fixture, Furnishing, GableTrim, ImageRgba, Level, MaterialRef,
    MaterialSpec, MoldingKind, MoldingLine, MoldingProfile, Opening, OpeningKind, Paint, Post, Roof, RoofPlane, RoofTrim, Room, RoomMolding,
    SymbolMesh, SymbolPart, Wall,
};
use cadcraft_geom::Vec2;

fn corners(at: [f64; 2], w: f64, d: f64) -> Vec<Vec2> {
    [[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]].map(|p| Vec2::new(at[0] + p[0], at[1] + p[1])).to_vec()
}

/// One of everything, all painted with material `m`.
fn model(class: &str) -> (ArchModel, Vec<String>) {
    let mut m = ArchModel::default();
    m.levels.push(Level { index: 0, ..Default::default() });
    m.images.insert("m".into(), ImageRgba::new(2, 2, [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]].concat()));
    m.materials.insert("m".into(), MaterialSpec { class: class.into(), texture: Some("m".into()), ..Default::default() });
    let wall = |id: u32, a: [f64; 2], b: [f64; 2]| Wall {
        id: ArchId(id),
        start: Vec2::new(a[0], a[1]),
        end: Vec2::new(b[0], b[1]),
        thickness: 0.2,
        height: 2.4,
        ..Default::default()
    };
    m.walls =
        vec![wall(0, [0.0, 0.0], [6.0, 0.0]), wall(1, [6.0, 0.0], [6.0, 4.0]), wall(2, [6.0, 4.0], [0.0, 4.0]), wall(3, [0.0, 4.0], [0.0, 0.0])];
    let arc = WallCurve { center: [12.0, 0.0], axis: [2.0, 0.0], ratio: 1.0, start: 0.0, sweep: std::f64::consts::FRAC_PI_2 };
    m.walls.push(Wall { curve: Some(arc), ..wall(4, [14.0, 0.0], [12.0, 2.0]) });
    m.rooms.push(Room { id: ArchId(0), polygon: corners([0.1, 0.1], 5.8, 3.8), ..Default::default() });
    let plane = |ring: Vec<Vec2>, base_edge: [f64; 4]| RoofPlane {
        ring,
        slope: 0.5,
        thickness: 0.2,
        eave_z: 2.4,
        fascia_depth: 0.1,
        soffit_depth: 0.1,
        base_edge,
        ..Default::default()
    };
    let slope = RoofPlane { overhang: 0.3, ..plane(corners([-0.4, -0.4], 6.8, 3.4), [-0.4, -0.4, 6.4, -0.4]) };
    let trim = RoofTrim { gutters: true, gable: GableTrim::Beams, ..Default::default() };
    m.roofs.push(Roof { id: ArchId(0), planes: vec![slope], trim, ..Default::default() });
    m.push_cabinet(Cabinet {
        width: 0.8,
        depth: 0.6,
        height: 0.9,
        doors: 2,
        drawers: 1,
        counter: true,
        counter_thickness: 0.04,
        rotation: 90.0,
        ..Default::default()
    });
    m.push_countertop(Countertop { polygon: corners([2.0, 6.0], 3.0, 0.6), ..Default::default() });
    m.fixtures.push(Fixture { id: ArchId(0), rotation: 180.0, width: 0.6, depth: 0.5, height: 0.8, ..Default::default() });
    let mut cube = cadcraft_arch3d::Mesh::new("cube", ArchId(0));
    cube.push_prism(&corners([-0.25, -0.25], 0.5, 0.5), 0.0, 0.5);
    let part = SymbolPart { positions: cube.positions.into(), normals: cube.normals.into(), indices: cube.indices.into(), ..Default::default() };
    m.symbols.insert("cube".into(), SymbolMesh { key: "cube".into(), parts: vec![part], ..Default::default() });
    m.push_furnishing(Furnishing { symbol: "cube".into(), size: [1.0; 3], rotation: 30.0, ..Default::default() });
    m.push_post(Post { material: Some("item:m".into()), ..Default::default() });
    // Trim: a baseboard, a molding line, a window's casing, and a framed cabinet with crown and light rail.
    let square = |w: f64, h: f64| MoldingProfile { points: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], ..Default::default() };
    m.rooms[0].moldings.push(RoomMolding { kind: MoldingKind::Base, profile: square(0.015, 0.1), ..Default::default() });
    m.push_molding_line(MoldingLine { profile: square(0.02, 0.06), points: corners([20.0, 0.0], 2.0, 1.0), ..Default::default() });
    let trim = || Some(CabinetMolding { profile: square(0.03, 0.05), ..Default::default() });
    m.push_cabinet(Cabinet {
        kind: CabinetKind::Wall,
        position: Vec2::new(0.0, 12.0),
        width: 0.8,
        depth: 0.35,
        height: 0.8,
        elevation: 1.4,
        doors: 2,
        construction: Construction::Framed,
        crown: trim(),
        light_rail: trim(),
        ..Default::default()
    });
    m.push_opening(Opening::new(ArchId(0), 2.0, 1.0, 1.2, OpeningKind::Window));
    m.push_opening(Opening::new(ArchId(0), 4.0, 0.9, 2.1, OpeningKind::Door));
    let mut keys: Vec<String> = (0..5).flat_map(|w| [format!("wall/w{w}/left"), format!("wall/w{w}/right")]).collect();
    keys.extend(
        [
            "room/r0/floor",
            "room/r0/ceiling",
            "roof/r0",
            "roof/r0/fascia",
            "roof/r0/rake",
            "roof/r0/soffit",
            "roof/r0/gutter",
            "roof/r0/timber",
            "cabinet/cb0/carcass",
            "cabinet/cb0/front",
            "cabinet/cb0/counter",
            "countertop/ct0",
            "fixture/fx0",
            "furnishing/f0/0",
            "room/r0/base",
            "moldingLine/ml0",
            "cabinet/cb1/crown",
            "cabinet/cb1/lightRail",
            "cabinet/cb1/frame",
            "opening/o0/casing",
            "opening/o0/frame",
            "opening/o1/leaf",
            "opening/o1/frame",
        ]
        .map(String::from),
    );
    for k in &keys {
        m.paints.insert(k.clone(), Paint { material: Some(MaterialRef::Item("m".into())), ..Default::default() });
    }
    (m, keys)
}

type V3 = [f64; 3];

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Count of triangles of `material`, of the mirrored ones and of the upright ones whose top is down.
fn lie(scene: &Scene3d, material: &str) -> [usize; 3] {
    let mut out = [0; 3];
    for m in scene.meshes.iter().filter(|m| m.material == material) {
        for t in m.indices.chunks_exact(3) {
            let p = |k: usize| m.positions[t[k] as usize].map(f64::from);
            let uv = |k: usize| m.uvs[t[k] as usize].map(f64::from);
            let e = |k: usize| [0, 1, 2].map(|c| p(k)[c] - p(0)[c]);
            let d = |k: usize| [uv(k)[0] - uv(0)[0], uv(k)[1] - uv(0)[1]];
            let n = cross(e(1), e(2));
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let det = d(1)[0] * d(2)[1] - d(2)[0] * d(1)[1];
            if len < 1e-6 || det.abs() < 1e-9 {
                continue;
            }
            out[0] += 1;
            // Images have their first row at the top, so v runs down: seen from the front, u and v
            // turn the other way round than the corners do.
            out[1] += usize::from(det > 0.0);
            let down = [0, 1, 2].map(|c| (e(2)[c] * d(1)[0] - e(1)[c] * d(2)[0]) / det);
            let steep = n[2].abs() / len < 0.7;
            out[2] += usize::from(steep && down[2] > 1e-4);
        }
    }
    out
}

#[test]
fn a_picture_is_upright_and_not_mirrored_on_every_painted_surface() {
    for class in ["other", "wood"] {
        let (model, keys) = model(class);
        let scene = Scene3d::build(&model);
        let post = scene.meshes.iter().find(|m| m.material.starts_with("column:")).unwrap().material.clone();
        for name in keys.iter().map(|k| format!("paint:{k}")).chain([post.clone()]) {
            let [all, mirrored, down] = lie(&scene, &name);
            assert!(all > 0, "{class}: {name} is drawn");
            assert_eq!(mirrored, 0, "{class}: {mirrored} of {all} triangles of {name} are mirrored");
            // The grain of a wood stands on end on a stile, and the picture with it.
            if class == "other" {
                assert_eq!(down, 0, "{class}: {down} of {all} triangles of {name} are upside down");
            }
        }
    }
}

#[test]
fn a_library_normal_map_points_its_green_up() {
    let (mut model, _) = model("other");
    model.images.insert("m:normal".into(), ImageRgba::new(1, 1, vec![128, 200, 230, 255]));
    let scene = Scene3d::build(&model);
    let def = &scene.materials["paint:wall/w0/left"];
    assert_eq!((def.normal_texture.as_deref(), def.normal_up), (Some("m:normal"), true));
}

#[test]
fn the_grain_runs_along_every_run_of_trim() {
    let (model, _) = model("wood");
    let scene = Scene3d::build(&model);
    for key in ["room/r0/base", "moldingLine/ml0", "cabinet/cb1/crown", "cabinet/cb1/lightRail"] {
        let mut runs = 0;
        for m in scene.meshes.iter().filter(|m| m.material == format!("paint:{key}")) {
            for t in m.indices.chunks_exact(3) {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    let (a, b) = (a as usize, b as usize);
                    let e = [0, 1, 2].map(|c| f64::from(m.positions[b][c] - m.positions[a][c]));
                    let level = e[2].abs() < 1e-6 && (e[0].abs() < 1e-6 || e[1].abs() < 1e-6);
                    let len = e[0].hypot(e[1]);
                    if level && len > 0.2 {
                        // A metre along the run is a metre of the picture's width.
                        assert!((f64::from(m.uvs[b][0] - m.uvs[a][0]).abs() / len - 1.0).abs() < 1e-3, "{key}: {e:?}");
                        runs += 1;
                    }
                }
            }
        }
        assert!(runs > 0, "{key} has runs");
    }
    // A cached scene repaints its trim.
    let same = |cache: &cadcraft_arch3d::SceneCache, model: &ArchModel, what: &str| {
        let (a, b) = (cache.scene(), Scene3d::build(model));
        assert_eq!(a.materials, b.materials, "{what}");
        let names = |s: &Scene3d| s.meshes.iter().map(|m| m.material.clone()).collect::<Vec<_>>();
        assert_eq!(names(a), names(&b), "{what}");
        for (a, b) in a.meshes.iter().zip(&b.meshes) {
            let sizes = |m: &cadcraft_arch3d::Mesh| (m.positions.len(), m.normals.len(), m.uvs.len(), m.indices.len());
            assert_eq!(sizes(a), sizes(b), "{what}: {}", a.material);
            assert!(a.normals.iter().flatten().all(|v| v.is_finite()), "{what}: {}", a.material);
            assert_eq!(a, b, "{what}: {}", a.material);
        }
        assert_eq!(a.digest(), b.digest(), "{what}");
    };
    let (mut cache, _) = cadcraft_arch3d::SceneCache::new(&model);
    same(&cache, &model, "at first");
    let mut next = model.clone();
    let keys = [
        "room/r0/base",
        "moldingLine/ml0",
        "opening/o0/casing",
        "opening/o0/frame",
        "opening/o1/leaf",
        "roof/r0/fascia",
        "roof/r0/gutter",
        "cabinet/cb1/crown",
    ];
    for key in keys {
        next.paints.insert(key.into(), Paint { material: Some(MaterialRef::Colour([9, 9, 9])), ..Default::default() });
        cache.update(&next);
        same(&cache, &next, key);
        next.paints.remove(key);
        cache.update(&next);
        same(&cache, &next, key);
    }
    // A material that gets its picture under the same paint is laid out again.
    next.materials.insert("m".into(), MaterialSpec { colour: [90; 3], ..Default::default() });
    cache.update(&next);
    same(&cache, &next, "a plain material");
    next.materials.clone_from(&model.materials);
    cache.update(&next);
    same(&cache, &next, "its picture again");
    // So it is when only the image comes later.
    let image = next.images.remove("m").unwrap();
    cache.update(&next);
    same(&cache, &next, "without its image");
    next.images.insert("m".into(), image);
    cache.update(&next);
    same(&cache, &next, "its image again");
}
