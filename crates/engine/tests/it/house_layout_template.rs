//! Sheets of a house drawing used as a template: the house stays behind, and the pictures the
//! drawing carries itself (a sheet's camera images have no file) come along.

use cadcraft_engine::Session;
use cadcraft_engine::cmd::file::{base64_encode, set_image_decoder};
use cadcraft_engine::doc::{Drawing, EntityKind, Raster};
use serde_json::{Value, json};

use crate::temp_dir::TempDir;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

const PICTURE: &str = "sheet-A1-1.png";

/// A house with a sheet picture of one `shade` stored in the drawing.
fn house(shade: u8) -> Session {
    crate::refedit_xref::hooks();
    set_image_decoder(|b| cadcraft_io::raster::decode(b).map_err(|e| e.to_string()));
    let mut s = Session::new();
    run(&mut s, "wall", json!({ "points": [[0, 0], [6, 0], [6, 4]], "thickness": 0.2 }));
    run(&mut s, "layout.set", json!({ "name": "Layout1" }));
    let png = cadcraft_io::raster::encode_png(&Raster::new(1, 1, vec![shade, shade, shade, 255]).unwrap()).unwrap();
    let data = base64_encode(&png);
    run(&mut s, "imageattach", json!({ "path": PICTURE, "name": PICTURE, "data": data, "at": [0, 0], "width": 10 }));
    s.doc_mut().unwrap().arch.sheet_images.insert(PICTURE.into(), data);
    s
}

/// The shade of each image in layout `name`, by its path.
fn pictures(d: &Drawing, name: &str) -> Vec<(String, Option<u8>)> {
    let shade = |path: &str| d.rasters.get(path).map(|r| r.rgba()[0]);
    let image = |k: &EntityKind| if let EntityKind::Image(i) = k { Some((i.path.clone(), shade(&i.path))) } else { None };
    d.layout(name).unwrap().entities.iter().filter_map(|e| image(&e.kind)).collect()
}

#[test]
fn a_sheet_brings_its_stored_picture_into_another_house() {
    let dir = TempDir::new("house-template");
    let path = dir.path_str("other.dxf");
    run(&mut house(200), "saveas", json!({ "path": path }));

    // A house whose own sheet has a picture of the same name.
    let mut s = house(90);
    let r = run(&mut s, "layout.template", json!({ "path": path, "layouts": ["Layout1"] }));
    let to = r["layouts"][0]["name"].as_str().unwrap().to_string();
    let d = s.doc().unwrap();
    assert_eq!(pictures(d, "Layout1"), [(PICTURE.to_string(), Some(90))]);
    assert_eq!(pictures(d, &to), [("sheet-A1-1-2.png".to_string(), Some(200))], "{r}");
    assert_eq!(d.arch.walls.len(), 2, "no wall of the other house came along");

    // Both are there again when the drawing is opened.
    let saved = dir.path_str("both.dxf");
    run(&mut s, "saveas", json!({ "path": saved }));
    let mut again = Session::new();
    run(&mut again, "open", json!({ "path": saved }));
    let d = again.doc().unwrap();
    assert_eq!((pictures(d, "Layout1")[0].1, pictures(d, &to)[0].1), (Some(90), Some(200)));
}

#[test]
fn a_template_of_a_sheet_holds_its_picture_and_no_house() {
    let dir = TempDir::new("house-template");
    let path = dir.path_str("sheet.dxf");
    run(&mut house(200), "layout.saveas", json!({ "name": "Layout1", "path": path }));
    let t = cadcraft_io::read(&std::fs::read(&path).unwrap(), "sheet.dxf").unwrap();
    assert!(t.arch.walls.is_empty() && t.model.iter().count() == 0);
    assert_eq!(t.arch.sheet_images.len(), 1);

    // A drawing in inches that takes the sheet stays one, also when it is opened again.
    let mut s = Session::new();
    s.doc_mut().unwrap().header.set_i64("INSUNITS", 1);
    let r = run(&mut s, "layout.template", json!({ "path": path, "layouts": ["Layout1"] }));
    let to = r["layouts"][0]["name"].as_str().unwrap().to_string();
    let saved = dir.path_str("inches.dxf");
    run(&mut s, "saveas", json!({ "path": saved }));
    let mut again = Session::new();
    run(&mut again, "open", json!({ "path": saved }));
    let d = again.doc().unwrap();
    assert_eq!((pictures(d, &to)[0].1, d.header.i64("INSUNITS", 0)), (Some(200), 1));
}
