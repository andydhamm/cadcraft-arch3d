//! Walls copied in one window of the program and pasted in another: they travel as DXF text with their doors and types.

use cadcraft_engine::Session;
use cadcraft_engine::cmd::clipboard::{load_system_text, system_text};
use serde_json::json;

#[test]
fn walls_reach_another_window_with_their_type() {
    crate::refedit_xref::hooks();
    let mut s = Session::new();
    let layer = |material: &str, thickness: f64, function: &str| json!({ "material": material, "thickness": thickness, "function": function });
    let layers = json!([layer("brick", 0.1, "finish"), layer("timber", 0.14, "structure")]);
    s.execute("walltype", &json!({ "name": "Brick", "layers": layers })).unwrap();
    s.execute("wall", &json!({ "points": [[1, 1], [6, 1]], "type": "Brick" })).unwrap();
    s.execute("wall", &json!({ "points": [[1, 5], [6, 5]], "type": "Brick" })).unwrap();
    s.execute("door", &json!({ "wall": "w0", "offset": 1.0, "width": 0.9, "height": 2.0 })).unwrap();
    s.execute("line", &json!({ "points": [[1, 2], [6, 2]] })).unwrap();
    let wall = cadcraft_doc::arch::arch_handle(s.doc().unwrap().arch.walls[0].id).hex();
    let line = s.doc().unwrap().model.last().unwrap().handle.hex();
    for (picked, lines) in [(vec![wall.clone()], 0), (vec![wall, line], 1)] {
        s.execute("copyclip", &json!({ "handles": picked })).unwrap();
        let text = system_text(&s).unwrap();
        let mut other = Session::new();
        assert!(load_system_text(&mut other, &text));
        other.execute("pasteclip", &json!({})).unwrap();
        let d = other.doc().unwrap();
        assert_eq!((d.arch.walls.len(), d.arch.openings.len(), d.model.len()), (1, 1, lines));
        let w = &d.arch.walls[0];
        assert_eq!((w.wall_type.as_str(), w.start.x, w.start.y), ("Brick", 1.0, 1.0));
        assert_eq!(d.arch.layered_parts(w).len(), 1);
        other.execute("undo", &json!({})).unwrap();
        assert!(other.doc().unwrap().arch.walls.is_empty());
    }
}
