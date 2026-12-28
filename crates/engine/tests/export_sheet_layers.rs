//! An exported drawing says which layers of the sheets another program leaves out: it goes by the layer list alone, where
//! the open plan view turned them off.
//!
//! In its own test binary, because it installs the io hooks, which are process-wide.

use cadcraft_engine::Session;
use cadcraft_engine::cmd::file::{IoHooks, set_io};
use cadcraft_engine::doc::{Common, EntityKind, Line, Space};
use serde_json::{Value, json};

fn go(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

#[test]
fn an_exported_drawing_says_what_other_programs_leave_out_of_the_sheets() {
    set_io(IoHooks { read: |_, _| Err("no reader here".into()), write: |d, _| Ok(cadcraft_io::write_dxf(d).into_bytes()), plot: None });
    let mut s = Session::new();
    go(&mut s, "new", json!({"metric": true}));
    go(&mut s, "wall", json!({"points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true, "thickness": 0.2, "exterior": true}));
    go(&mut s, "sheet", json!({"name": "Plans", "number": "A-1", "title": "Plans", "views": [{"view": "Floor Plan", "level": 0, "scale": 50}]}));
    go(&mut s, "layer.new", json!({"name": "NOTES"}));
    go(&mut s, "layer.new", json!({"name": "PLAN"}));
    go(&mut s, "layer.new", json!({"name": "FAR"}));
    go(&mut s, "elevation", json!({"side": "south", "name": "Front"}));
    go(&mut s, "door", json!({"wall": "w0", "offset": 2.0}));
    go(&mut s, "schedule", json!({"kind": "door", "at": [40, 0]}));
    go(&mut s, "sheet", json!({"name": "Rest", "number": "A-2", "title": "Rest", "views": ["v0", {"schedule": "s0"}]}));
    let on = |layer: &str| Common { layer: layer.into(), ..Default::default() };
    let line = || EntityKind::Line(Line { a: Default::default(), b: cadcraft_geom::Vec3::new(9.0, 9.0, 0.0) });
    let d = s.doc_mut().unwrap();
    d.add(&Space::Paper("Plans".into()), on("NOTES"), line()).unwrap();
    d.add(&Space::Model, on("PLAN"), line()).unwrap();
    let far = Line { a: cadcraft_geom::Vec3::new(900.0, 900.0, 0.0), b: cadcraft_geom::Vec3::new(909.0, 900.0, 0.0) };
    d.add(&Space::Model, on("FAR"), EntityKind::Line(far)).unwrap();
    let warned = |s: &mut Session, format: &str| {
        let r = go(s, "export", json!({"format": format}));
        let list = r["warnings"].as_array().cloned().unwrap_or_default();
        list.iter().filter_map(|w| w.as_str()).find(|w| w.contains("Other programs")).map(str::to_string)
    };
    assert_eq!(warned(&mut s, "dxf"), None);
    go(&mut s, "planview.open", json!({"name": "Floor Plan"}));
    assert_eq!(warned(&mut s, "dxf"), None, "a view that turns none of them off");
    go(&mut s, "planview.open", json!({"name": "Framing Plan"}));
    for format in ["dxf", "dwg"] {
        let w = warned(&mut s, format).unwrap();
        // The line of the model that the plan on the sheet shows is lost as well, what no sheet shows is not named.
        let names: Vec<&str> = w.split(": ").nth(1).unwrap().split(". ").next().unwrap().split(", ").collect();
        for lost in ["NOTES", "A-ANNO-TTLB", "A-ANNO-SCHD", "PLAN", "A-DOOR"] {
            assert!(names.contains(&lost), "{lost}: {w}");
        }
        assert!(!names.contains(&"FAR") && !names.contains(&"A-ELEV") && !names.contains(&"A-WALL"), "{w}");
    }
    for view in ["Roof Plan", "Site", "Reflected Ceiling"] {
        go(&mut s, "planview.open", json!({"name": view}));
        let w = warned(&mut s, "dxf").unwrap();
        assert!(["A-ELEV", "NOTES", "PLAN"].iter().all(|l| w.contains(l)), "{view}: {w}");
    }
    assert_eq!(warned(&mut s, "svg"), None);
    go(&mut s, "planview.open", json!({"name": "Working"}));
    assert_eq!(warned(&mut s, "dxf"), None);
}
