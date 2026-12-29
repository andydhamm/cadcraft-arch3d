//! The sample plans in `docs/arch3d/samples`, run without the package they take their models from: every command and
//! parameter is one the program knows, and nothing but the package is missing.

use std::collections::BTreeSet;
use std::path::PathBuf;

use cadcraft_engine::Session;
use cadcraft_engine::library::{LibraryIo, set_library_io};
use serde_json::Value;

const PLANS: [&[&str]; 5] = [
    &["craftsman/house", "craftsman/day"],
    &["craftsman/house", "craftsman/dusk"],
    &["modern/house", "modern/day"],
    &["modern/house", "modern/dusk"],
    &["kitchen/kitchen"],
];

fn read(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/arch3d/samples").join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The items of the package that `v` names.
fn pack_items(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) if s.starts_with("arch3d-samples:") => {
            out.insert(s.clone());
        }
        Value::Array(list) => list.iter().for_each(|v| pack_items(v, out)),
        Value::Object(o) => o.values().for_each(|v| pack_items(v, out)),
        _ => {}
    }
}

#[test]
fn every_command_of_the_sample_plans_is_known_and_only_the_package_is_missing() {
    // Some items are in the set that comes with the program.
    set_library_io(LibraryIo {
        read_glb: cadcraft_io::gltf_read::read_glb,
        read_image: cadcraft_io::image_read::read_image,
        encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
        sample: cadcraft_io::library::sample_files,
    });
    for parts in PLANS {
        let mut s = Session::empty();
        s.new_drawing(true);
        s.set_views_deferred(true);
        for part in parts {
            for (i, step) in read(part).as_array().expect("a list of steps").iter().enumerate() {
                let (cmd, params) = (step["cmd"].as_str().expect("a command"), &step["params"]);
                let Err(e) = s.execute(cmd, params) else { continue };
                let (e, mut items) = (e.to_string(), BTreeSet::new());
                pack_items(params, &mut items);
                // The lights of furnishings are set by number, and without the package there are none.
                let left_out =
                    items.iter().any(|id| e.contains(id.as_str())) || (cmd == "furnishing.edit" && e.contains(params["id"].as_str().unwrap_or("?")));
                assert!(left_out && !e.contains("is not a parameter"), "{part} step {i}, {cmd} {params}: {e}");
            }
        }
        let arch = &s.doc().expect("a drawing").arch;
        assert!(!arch.walls.is_empty() && !arch.openings.is_empty() && !arch.rooms.is_empty() && !arch.cameras.is_empty(), "{parts:?} is a house");
    }
}

#[test]
fn the_package_lists_the_items_the_plans_use_and_no_other() {
    let mut used = BTreeSet::new();
    PLANS.iter().flat_map(|parts| parts.iter()).for_each(|part| pack_items(&read(part), &mut used));
    let pack = &read("pack")[0]["params"];
    let listed: BTreeSet<String> = pack["items"].as_object().expect("the items").keys().cloned().collect();
    assert_eq!(listed, used);
    assert!(pack["sha256"].as_str().is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())), "a checksum");
    assert!(pack["bytes"].as_u64().is_some_and(|n| n > 0), "a size");
    assert!(pack["address"].as_str().is_some_and(|a| a.starts_with("https://") && a.ends_with(".zip")), "an address");
}
