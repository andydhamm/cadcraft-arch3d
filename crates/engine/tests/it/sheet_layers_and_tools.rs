//! The layer tools under an open plan view: a sheet keeps the layers as they were found, and what a tool puts back is the
//! plan's or one's own as it was.

use cadcraft_engine::doc::Space;
use cadcraft_engine::{Input, Session};
use serde_json::{Value, json};

type Look = Vec<(String, bool, bool, u8)>;

fn run(s: &mut Session, id: &str, p: Value) {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"));
}

/// A house with a roof layer that the open floor plan turns off, a line on it and one on a layer of one's own.
fn session() -> Session {
    let mut s = Session::new();
    run(&mut s, "new", json!({ "metric": true }));
    run(&mut s, "wall", json!({ "points": [[0, 0], [8, 0], [8, 6], [0, 6]], "closed": true }));
    for name in ["A-ROOF", "MINE"] {
        if s.doc().unwrap().layer(name).is_none() {
            run(&mut s, "layer.new", json!({ "name": name }));
        }
        run(&mut s, "layer.current", json!({ "name": name }));
        run(&mut s, "line", json!({ "points": [[0, 0], [3, 3]] }));
    }
    run(&mut s, "planview.open", json!({ "name": "Floor Plan" }));
    assert!(!table(&s, "A-ROOF") && on_sheet(&s, "A-ROOF"), "the view turns the layer off, a sheet shows it");
    s
}

fn table(s: &Session, layer: &str) -> bool {
    s.doc().unwrap().layer(layer).unwrap().visible()
}

fn on_sheet(s: &Session, layer: &str) -> bool {
    s.shown_doc().unwrap().shown_on(true).layer(layer).unwrap().visible()
}

fn looks(s: &Session) -> [Look; 2] {
    [false, true].map(|paper| s.doc().unwrap().shown_on(paper).layers.iter().map(|l| (l.name.clone(), l.on, l.frozen, l.transparency)).collect())
}

fn line_on(s: &Session, layer: &str) -> String {
    s.doc().unwrap().model.iter().find(|e| e.common.layer == layer).unwrap().handle.hex()
}

#[test]
fn unisolate_and_previous_put_back_both_looks() {
    let mut s = session();
    let before = looks(&s);
    let mine = json!({ "handles": [line_on(&s, "MINE")] });
    run(&mut s, "layiso", mine.clone());
    assert!(!on_sheet(&s, "A-ROOF") && !table(&s, "A-WALL"), "one turned the others off oneself");
    run(&mut s, "layuniso", json!({}));
    assert_eq!(looks(&s)[0], before[0], "the plan after LAYUNISO");
    run(&mut s, "layerp", json!({}));
    run(&mut s, "layiso", mine.clone());
    run(&mut s, "layerp", json!({}));
    run(&mut s, "layoff", mine);
    assert!(!on_sheet(&s, "MINE"));
    run(&mut s, "layerp", json!({}));
    assert!(on_sheet(&s, "MINE"));
}

#[test]
fn previous_after_a_layer_state_brings_the_plans_doing_back() {
    let mut s = session();
    run(&mut s, "layerstate.save", json!({ "name": "now" }));
    let before = looks(&s);
    run(&mut s, "layon", json!({}));
    assert!(table(&s, "A-ROOF"));
    let all_on = looks(&s);
    run(&mut s, "layerstate.restore", json!({ "name": "now" }));
    assert_eq!(looks(&s), before);
    run(&mut s, "layerp", json!({}));
    assert_eq!(looks(&s), all_on);
}

#[test]
fn walking_shows_the_chosen_layers_on_a_sheet_too() {
    let mut s = session();
    let before = looks(&s);
    run(&mut s, "layout.set", json!({ "name": "Layout1" }));
    assert!(matches!(s.layout_space(), Space::Paper(_)));
    s.start("laywalk").unwrap();
    let walk = s.layer_walk().unwrap();
    assert!(walk.layers.iter().any(|l| l.name == "A-ROOF" && l.visible), "the sheet shows it");
    s.input(Input::Text("MINE".into())).unwrap();
    assert!(on_sheet(&s, "MINE") && !on_sheet(&s, "A-ROOF") && !on_sheet(&s, "A-WALL"));
    s.input(Input::Text("A-ROOF".into())).unwrap();
    assert!(on_sheet(&s, "A-ROOF") && !on_sheet(&s, "MINE"));
    s.input(Input::Cancel).unwrap();
    assert_eq!(looks(&s), before, "walking changes nothing");
    run(&mut s, "laywalk", json!({ "layers": ["A-ROOF"] }));
    let [plan, sheet] = looks(&s);
    assert_eq!(plan, sheet, "what one kept oneself is so on the sheets as well");
    run(&mut s, "layerp", json!({}));
    assert_eq!(looks(&s), before);
}

#[test]
fn a_pick_on_a_sheet_goes_by_the_layers_of_the_sheet() {
    let mut s = session();
    run(&mut s, "layout.set", json!({ "name": "Layout1" }));
    let picked = s.pick_doc().unwrap();
    assert!(picked.layer("A-ROOF").unwrap().visible());
    assert!(std::sync::Arc::ptr_eq(&picked, &s.pick_doc().unwrap()), "made once for a drawing");
    run(&mut s, "layer.set", json!({ "name": "A-ROOF", "on": false }));
    assert!(!s.pick_doc().unwrap().layer("A-ROOF").unwrap().visible());
    run(&mut s, "layout.set", json!({ "name": "Model" }));
    assert!(std::sync::Arc::ptr_eq(&s.pick_doc().unwrap(), &s.state().unwrap().doc));
}

#[test]
fn a_template_of_a_sheet_has_the_layers_the_sheet_shows() {
    let mut s = session();
    run(&mut s, "layout.set", json!({ "name": "Layout1" }));
    run(&mut s, "layer.current", json!({ "name": "MINE" }));
    run(&mut s, "line", json!({ "points": [[1, 1], [2, 2]] }));
    let line = s.doc().unwrap().layout("Layout1").unwrap().entities.iter().find(|e| e.common.layer == "MINE").unwrap().handle.hex();
    run(&mut s, "properties.set", json!({ "handles": [line], "layer": "A-ROOF" }));
    let file = std::env::temp_dir().join(format!("cadcraft-sheet-layers-{}.dwt", std::process::id()));
    run(&mut s, "layout.saveas", json!({ "path": file, "name": "Layout1" }));
    let written = cadcraft_io::read(&std::fs::read(&file).unwrap(), "t.dwt").unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(written.layer("A-ROOF").unwrap().visible());
}
