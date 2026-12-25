//! Everything the 3D scene draws is known as itself: the object a click on a mesh selects, inspects
//! and deletes is the one the mesh was made from.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use cadcraft_arch3d::incremental::{object_key, object_kind_of};
use cadcraft_arch3d::probe::mesh_label;
use cadcraft_doc::arch::arch_object;
use cadcraft_engine::Session;
use serde_json::{Value, json};

fn session() -> Session {
    cadcraft_engine::library::set_library_io(cadcraft_engine::library::LibraryIo {
        read_glb: cadcraft_io::gltf_read::read_glb,
        read_image: cadcraft_io::image_read::read_image,
        encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
        sample: cadcraft_io::library::sample_files,
    });
    let mut s = Session::new();
    s.new_drawing(true);
    s.library = cadcraft_engine::library::Library::with_user_dir(None);
    s
}

fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// The kinds of the objects `s` draws, each checked to be the one its meshes name.
fn owners(s: &Session, what: &str) -> BTreeSet<String> {
    let model = &s.doc().unwrap().arch;
    let mut kinds = BTreeSet::new();
    let mut wrong = BTreeSet::new();
    for mesh in &cadcraft_arch3d::Scene3d::build(model).meshes {
        let key = object_key(mesh);
        let label = key.kind.label(key.id);
        let object = arch_object(key.kind.handle(key.id)).unwrap_or_else(|| panic!("{label} has a handle"));
        let there = model.object_layer(object.kind, object.id).is_some();
        if object.label != label || !there || mesh_label(mesh) != label {
            wrong.insert(format!(
                "{} is {} by its handle, {label} by its owner ({:?}), {} when probed, there: {there}",
                mesh.material,
                object.label,
                object_kind_of(mesh),
                mesh_label(mesh)
            ));
        }
        kinds.insert(object.kind.to_string());
    }
    assert!(wrong.is_empty(), "{what}: {wrong:#?}");
    kinds
}

#[test]
fn every_mesh_of_the_showcase_houses_names_its_own_object() {
    let mut kinds = BTreeSet::new();
    for name in ["bilevel", "phase-18-demo", "phase-19-demo", "phase-20-demo"] {
        let mut s = session();
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../docs/arch3d/showcase/{name}.json"));
        let steps: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        s.set_views_deferred(true);
        for step in steps.iter().filter(|x| !matches!(x["cmd"].as_str(), Some("render" | "plot" | "save" | "saveas"))) {
            let _ = s.execute(step["cmd"].as_str().unwrap(), &step["params"]);
        }
        kinds.extend(owners(&s, name));
    }
    let mut s = session();
    run(
        &mut s,
        "wall",
        json!({"points": [[0, 0], [11.5, 0], [11.5, 8.5], [0, 8.5]], "closed": true, "thickness": 0.25, "height": 2.9, "exterior": true}),
    );
    run(&mut s, "roomdetect", json!({}));
    run(&mut s, "door", json!({"wall": "w0", "offset": 5.75, "width": 1.05, "height": 2.15, "hardware": "hardware:door-passage-lever"}));
    run(&mut s, "window", json!({"wall": "w0", "offset": 2.3, "width": 2.1, "height": 1.45, "sill": 0.85}));
    run(&mut s, "roofauto", json!({"style": "gable", "pitchRise": 8, "pitchRun": 12, "overhang": 0.55, "gableTrim": "truss", "rafterTails": 0.6}));
    run(&mut s, "dormer", json!({"at": [5.75, 1.1], "kind": "shed", "width": 3.6, "wallHeight": 1.0, "pitch": 3}));
    run(&mut s, "wall.trim", json!({"style": "craftsman", "baseHeight": 0.75}));
    run(&mut s, "opening.trim", json!({"style": "craftsman", "sides": "outside"}));
    run(&mut s, "deck", json!({"points": [[0.2, -2.6], [11.3, -2.6], [11.3, -0.125], [0.2, -0.125], [0.2, -2.6]], "height": 0.15, "name": "Porch"}));
    for x in [0.65, 4.35] {
        run(
            &mut s,
            "post",
            json!({"at": [x, -2.25], "size": 0.36, "topSize": 0.26, "height": 2.33, "style": "craftsman", "pierHeight": 0.95, "pierWidth": 0.56}),
        );
    }
    run(&mut s, "beam", json!({"from": [0.65, -2.25], "to": [4.35, -2.25], "width": 0.2, "depth": 0.28, "bottom": 2.33}));
    run(&mut s, "terrain", json!({"boundary": [[-30, -30], [42, -30], [42, 34], [-30, 34]], "elevation": -0.02}));
    run(&mut s, "terrain.modify", json!({"path": {"kind": "sidewalk", "polyline": [[5.75, -3], [5.75, -12]], "width": 1.2}}));
    run(&mut s, "plant", json!({"species": "Sugar Maple", "at": [-8, -8]}));
    kinds.extend(owners(&s, "a craftsman house"));
    for kind in [
        "wall",
        "opening",
        "room",
        "roof",
        "stair",
        "railing",
        "terrain",
        "terrain.modifier",
        "plant",
        "lightfixture",
        "cabinet",
        "fixture",
        "furnishing",
        "post",
        "beam",
        "dormer",
    ] {
        assert!(kinds.contains(kind), "nothing of kind {kind} was drawn: {kinds:?}");
    }
}

#[test]
fn a_click_on_the_ground_is_the_ground_and_a_click_on_a_path_the_path() {
    let mut s = session();
    run(&mut s, "wall", json!({"points": [[0, 0], [10, 0]], "thickness": 0.2, "height": 2.7}));
    run(&mut s, "terrain", json!({"boundary": [[-30, -30], [30, -30], [30, 30], [-30, 30]]}));
    run(&mut s, "terrain.modify", json!({"path": {"kind": "sidewalk", "polyline": [[5, -12], [5, -18]], "width": 2}}));
    let mut look_at = |at: [f64; 2]| {
        let camera = json!({"kind": "full", "eye": [at[0], at[1] - 5.0, 5], "target": [at[0], at[1], 0]});
        run(&mut s, "pick3d", json!({"camera": camera, "size": [100, 100], "pixel": [50, 50]}))["hit"].clone()
    };
    let (ground, path) = (look_at([-10.0, -15.0]), look_at([5.0, -15.0]));
    assert_eq!((ground["id"].clone(), ground["part"].clone()), (json!("t0"), json!("terrain")));
    assert_eq!((path["id"].clone(), path["part"].clone()), (json!("tm0"), json!("path")));
    // Erased by those handles, they go and the wall stays.
    let by = |hit: &Value| json!({"handles": [hit["handle"]]});
    run(&mut s, "erase", by(&path));
    let arch = |s: &Session| s.doc().unwrap().arch.clone();
    assert_eq!((arch(&s).walls.len(), arch(&s).terrain.map(|t| t.modifiers.len())), (1, Some(0)));
    run(&mut s, "erase", by(&ground));
    assert_eq!((arch(&s).walls.len(), arch(&s).terrain), (1, None));
}
