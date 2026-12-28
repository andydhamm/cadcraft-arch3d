//! A house with one of everything the house commands make, on two levels.

use cadcraft_engine::Session;
use cadcraft_engine::library::{LibraryIo, set_library_io};
use serde_json::{Value, json};

/// The commands that build it. What each makes is said beside it.
fn steps() -> Vec<(&'static str, Value)> {
    let ring = json!([[0, 0], [8, 0], [8, 7], [0, 7], [0, 0]]);
    vec![
        // w0 south, w1 east, w2 north, w3 west.
        ("wall", json!({"points": ring, "exterior": true, "level": 0})),
        // w4, between r0 and r1.
        ("wall", json!({"points": [[0, 4], [8, 4]], "type": "interior", "level": 0})),
        ("level", json!({"above": 0, "name": "Upper Floor"})),
        // w5 to w8, and w9 between r2 and r3. The deck is r4.
        ("wall", json!({"points": ring, "exterior": true, "level": 1})),
        ("wall", json!({"points": [[0, 4], [8, 4]], "type": "interior", "level": 1})),
        ("roomdetect", json!({})),
        // o0 and o1.
        ("door", json!({"wall": "w0", "offset": 2, "width": 0.9, "height": 2.1})),
        ("window", json!({"wall": "w0", "offset": 6, "width": 1.2, "height": 1.2, "sill": 0.9})),
        ("roofauto", json!({"level": 1})),
        // dm0 and dm1.
        ("dormer", json!({"at": [4, 1.5], "level": 1})),
        ("skylight", json!({"at": [4, 5], "level": 1})),
        ("stair", json!({"start": [6, 1], "direction": 90, "fromLevel": 0, "toLevel": 1})),
        ("deck", json!({"polygon": [[-4, 0], [0, 0], [0, 3], [-4, 3], [-4, 0]], "height": 0.3, "level": 0})),
        ("railing", json!({"points": [[10, 0], [12, 0]], "level": 0})),
        ("post", json!({"at": [10, 4], "level": 0})),
        ("post", json!({"at": [13, 4], "level": 0})),
        ("beam", json!({"from": [10, 4], "to": [13, 4], "level": 0})),
        ("moldingline", json!({"points": [[1, 1], [3, 1], [3, 3]], "elevation": 1, "level": 0})),
        ("room.moldings", json!({"id": "r0", "moldings": [{"kind": "base"}]})),
        ("foundation", json!({"kind": "stem", "level": 0})),
        ("cabinet", json!({"kind": "base", "wall": "w2", "offset": 1.5, "level": 0})),
        ("cabinet", json!({"kind": "wall", "wall": "w2", "offset": 1.5, "level": 0})),
        ("fixture", json!({"kind": "toilet", "wall": "w2", "offset": 4, "level": 0})),
        ("countertop", json!({"polygon": [[5, 5], [6, 5], [6, 6], [5, 6], [5, 5]], "top": 0.9, "thickness": 0.04, "level": 0})),
        ("backsplash", json!({"counter": "cb0"})),
        ("tray", json!({"room": "r2", "depth": 0.1, "inset": 0.8})),
        ("soffit", json!({"rect": [[6, 5], [7, 6]], "depth": 0.3, "level": 0})),
        // el0 and el1.
        ("outlet", json!({"kind": "duplex", "wall": "w4", "offset": 1, "side": "left"})),
        ("switch", json!({"kind": "single-pole", "wall": "w4", "offset": 2, "side": "left"})),
        // lf0, lf1 and a strip, lf2.
        ("lightfixture", json!({"at": [2, 2], "level": 0})),
        ("lightfixture", json!({"at": [3, 2], "level": 0})),
        ("lightfixture", json!({"type": "LED strip", "points": [[1, 5], [3, 5]], "level": 0})),
        ("connection", json!({"from": "el1", "to": ["lf0"]})),
        ("lightset", json!({"name": "Dim", "lights": {"lf0": {"on": true, "brightness": 0.4}}})),
        ("library.place", json!({"item": "armchair", "at": [2, 2.5], "level": 0})),
        ("site", json!({"latitude": 51, "longitude": -114, "trueNorth": 10})),
        ("terrain", json!({"boundary": [[-30, -30], [30, -30], [30, 30], [-30, 30]], "elevation": -0.3})),
        ("terrain.modify", json!({"hill": {"center": [-20, -20], "height": 1, "radius": 4}})),
        ("plant", json!({"species": "Sugar Maple", "at": [-15, 15]})),
        ("sunangle", json!({"name": "June", "date": "2026-06-21", "time": "12:00"})),
        ("camera", json!({"name": "Front", "kind": "orbit", "azimuth": 180, "elevation": 10, "distance": 20, "target": [4, 3, 1]})),
        ("camera", json!({"name": "Eye", "kind": "full", "eye": [4, -10, 1.6], "target": [4, 3, 1]})),
        ("camera", json!({"name": "Over", "kind": "overview", "level": 0})),
        ("elevation", json!({"side": "south", "name": "South", "scale": 200})),
        ("view.note", json!({"view": "v0", "text": "Brick", "at": [1, 1]})),
        ("planview", json!({"name": "Extra", "level": 0, "open": false})),
        ("sheet", json!({"name": "A1", "view": "v0", "scale": 200})),
        ("schedule", json!({"kind": "door", "at": [40, 40]})),
        ("dimauto", json!({"level": 0})),
        // A frame, which does not show.
        ("framing", json!({"enabled": true})),
    ]
}

/// The house, in a session of its own with an empty library folder.
pub fn house() -> Session {
    set_library_io(LibraryIo {
        read_glb: cadcraft_io::gltf_read::read_glb,
        read_image: cadcraft_io::image_read::read_image,
        encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
        sample: cadcraft_io::library::sample_files,
    });
    let mut s = Session::new();
    for (cmd, p) in steps() {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    }
    s
}
