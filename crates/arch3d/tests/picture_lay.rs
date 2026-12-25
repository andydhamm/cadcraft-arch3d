//! Which way a picture lies on every kind of painted surface: read from the front it is not
//! mirrored, and on anything upright its top is up.
#![allow(clippy::unwrap_used, clippy::panic)]

use cadcraft_arch3d::Scene3d;
use cadcraft_doc::ArchId;
use cadcraft_doc::arch::curve::WallCurve;
use cadcraft_doc::arch::{
    ArchModel, Cabinet, Countertop, Fixture, Furnishing, ImageRgba, MaterialRef, MaterialSpec, Paint, Post, Roof, RoofPlane, Room, SymbolMesh,
    SymbolPart, Wall,
};
use cadcraft_geom::Vec2;

fn corners(at: [f64; 2], w: f64, d: f64) -> Vec<Vec2> {
    [[0.0, 0.0], [w, 0.0], [w, d], [0.0, d]].map(|p| Vec2::new(at[0] + p[0], at[1] + p[1])).to_vec()
}

/// One of everything, all painted with material `m`.
fn model(class: &str) -> (ArchModel, Vec<String>) {
    let mut m = ArchModel::default();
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
    m.rooms.push(Room { id: ArchId(0), polygon: corners([0.0, 0.0], 4.0, 3.0), ..Default::default() });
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
    m.roofs.push(Roof { id: ArchId(0), planes: vec![plane(corners([0.0, 0.0], 6.0, 3.0), [0.0, 0.0, 6.0, 0.0])], ..Default::default() });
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
    let part = SymbolPart { positions: cube.positions, normals: cube.normals, indices: cube.indices, ..Default::default() };
    m.symbols.insert("cube".into(), SymbolMesh { key: "cube".into(), parts: vec![part], ..Default::default() });
    m.push_furnishing(Furnishing { symbol: "cube".into(), size: [1.0; 3], rotation: 30.0, ..Default::default() });
    m.push_post(Post { material: Some("item:m".into()), ..Default::default() });
    let mut keys: Vec<String> = (0..5).flat_map(|w| [format!("wall/w{w}/left"), format!("wall/w{w}/right")]).collect();
    keys.extend(
        [
            "room/r0/floor",
            "room/r0/ceiling",
            "roof/r0",
            "cabinet/cb0/carcass",
            "cabinet/cb0/front",
            "cabinet/cb0/counter",
            "countertop/ct0",
            "fixture/fx0",
            "furnishing/f0/0",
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
