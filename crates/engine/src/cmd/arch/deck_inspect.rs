//! The `decks` rows of `arch.inspect` with `decks: true` (phase 17).
//!
//! One row per Deck room: its top, the direction its boards run (degrees in [0, 180)) and the frame
//! under it (`cadcraft_arch::deck::frame`): the ledger, joists, rims, beams as centre lines, and the
//! posts with the grade each stands on. A deck without a frame keeps `ledger` null and empty lists.

use cadcraft_arch::deck::{self, Member};
use cadcraft_doc::arch::{ArchModel, RoomType, room_label, wall_label};
use cadcraft_geom::Vec2;
use serde_json::{Map as JsonMap, Value, json};

fn point(p: Vec2) -> Value {
    json!([p.x, p.y])
}

fn line(m: &Member) -> Value {
    json!([point(m.a), point(m.b)])
}

/// Add `decks` to `out` when `p` asks for it. Read-only.
pub(crate) fn inspect_decks(model: &ArchModel, p: &Value, out: &mut JsonMap<String, Value>) {
    if p.get("decks").and_then(Value::as_bool) != Some(true) {
        return;
    }
    let grade = deck::site_grade(model);
    let rows: Vec<Value> = model
        .rooms
        .iter()
        .filter(|r| r.room_type == RoomType::Deck)
        .map(|r| {
            let elevation = model.level(r.level).map_or(0.0, |l| l.elevation);
            let frame = deck::frame(model, r, &grade);
            let boards = match &frame {
                Some(f) => f.board_dir.y.atan2(f.board_dir.x).to_degrees(),
                None => r.deck_boards.filter(|b| b.is_finite()).unwrap_or(0.0),
            };
            let boards = boards.rem_euclid(180.0);
            let boards = if boards.is_finite() { boards } else { 0.0 };
            let mut row = json!({
                "id": room_label(r.id),
                "name": r.name,
                "level": r.level,
                "height": r.deck_height.unwrap_or(0.0),
                "topZ": elevation + r.deck_height.unwrap_or(0.0),
                "boardDirection": boards,
                "ledger": null,
                "joists": [],
                "rims": [],
                "beams": [],
                "posts": [],
                "postGrades": [],
            });
            if let (Some(f), Some(obj)) = (&frame, row.as_object_mut()) {
                let edges = deck::deck_edges(model, r);
                if let (Some(l), Some(e)) = (&f.ledger, deck::ledger_edge(&edges).and_then(|i| edges.get(i))) {
                    obj.insert("ledger".to_string(), json!({ "edge": e.index, "wall": e.wall.map(wall_label), "line": line(l) }));
                }
                obj.insert("joists".to_string(), Value::Array(f.joists.iter().map(line).collect()));
                obj.insert("rims".to_string(), Value::Array(f.rims.iter().map(line).collect()));
                obj.insert("beams".to_string(), Value::Array(f.beams.iter().map(line).collect()));
                obj.insert("posts".to_string(), Value::Array(f.posts.iter().map(|p| point(p.at)).collect()));
                obj.insert("postGrades".to_string(), Value::Array(f.posts.iter().map(|p| json!(p.grade)).collect()));
            }
            row
        })
        .collect();
    out.insert("decks".to_string(), Value::Array(rows));
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_doc::arch::Room;
    use cadcraft_doc::{ArchId, Wall};

    fn model(boards: Option<f64>) -> ArchModel {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        m.rooms.push(Room {
            id: ArchId(3),
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(2.0, 8.1), Vec2::new(6.0, 8.1), Vec2::new(6.0, 11.1), Vec2::new(2.0, 11.1)],
            deck_height: Some(0.9),
            deck_boards: boards,
            ..Room::default()
        });
        m
    }

    fn rows(m: &ArchModel) -> Vec<Value> {
        let mut out = JsonMap::new();
        inspect_decks(m, &json!({"decks": true}), &mut out);
        out.get("decks").and_then(Value::as_array).cloned().unwrap_or_default()
    }

    #[test]
    fn decks_rows_report_the_frame() {
        let m = model(None);
        let rows = rows(&m);
        assert_eq!(rows.len(), 1);
        let d = &rows[0];
        assert_eq!(d["id"], "r3");
        assert_eq!(d["boardDirection"].as_f64(), Some(0.0));
        assert_eq!(d["ledger"]["wall"], "w0");
        assert_eq!(d["ledger"]["edge"], 0);
        assert_eq!(d["joists"].as_array().map(Vec::len), Some(9));
        assert_eq!(d["rims"].as_array().map(Vec::len), Some(3));
        assert_eq!(d["beams"].as_array().map(Vec::len), Some(1));
        assert_eq!(d["posts"].as_array().map(Vec::len), Some(3));
        assert_eq!(d["postGrades"], json!([0.0, 0.0, 0.0]));
        let x = d["posts"][1][0].as_f64().unwrap_or(f64::NAN);
        assert!((x - 4.0).abs() < 1e-9);
        // The direction is reported in [0, 180).
        let turned = rows_of(Some(-90.0));
        assert_eq!(turned[0]["boardDirection"].as_f64().map(|v| v.round()), Some(90.0));
        // No frame: nothing but the row.
        let mut flat = model(None);
        flat.rooms[0].deck_height = None;
        let r = &rows_of_model(&flat)[0];
        assert!(r["ledger"].is_null() && r["joists"] == json!([]) && r["posts"] == json!([]));
        // Not asked: no rows.
        let mut out = JsonMap::new();
        inspect_decks(&m, &json!({}), &mut out);
        assert!(out.is_empty());
    }

    fn rows_of(boards: Option<f64>) -> Vec<Value> {
        rows(&model(boards))
    }

    fn rows_of_model(m: &ArchModel) -> Vec<Value> {
        rows(m)
    }

    #[test]
    fn decks_rows_multiple_decks() {
        let mut m = ArchModel::default();
        m.push_wall(Wall::new(Vec2::new(10.0, 8.0), Vec2::new(0.0, 8.0), 0.2));
        m.rooms.push(Room {
            id: ArchId(3),
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(2.0, 8.1), Vec2::new(6.0, 8.1), Vec2::new(6.0, 11.1), Vec2::new(2.0, 11.1)],
            deck_height: Some(0.9),
            ..Room::default()
        });
        m.rooms.push(Room {
            id: ArchId(4),
            room_type: RoomType::Deck,
            polygon: vec![Vec2::new(7.0, 8.1), Vec2::new(10.0, 8.1), Vec2::new(10.0, 11.1), Vec2::new(7.0, 11.1)],
            deck_height: Some(1.2),
            ..Room::default()
        });
        let rows = rows(&m);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["id"], "r3");
        assert_eq!(rows[1]["id"], "r4");
        assert_eq!((&rows[1]["height"], &rows[1]["topZ"]), (&json!(1.2), &json!(1.2)));
    }

    #[test]
    fn decks_row_without_height_has_top_at_elevation() {
        let mut m = model(None);
        m.rooms[0].deck_height = None;
        let rows = rows(&m);
        assert_eq!((&rows[0]["height"], &rows[0]["topZ"]), (&json!(0.0), &json!(0.0)));
    }

    #[test]
    fn decks_rows_not_asked_for_is_empty() {
        let m = model(None);
        let mut out = JsonMap::new();
        inspect_decks(&m, &json!({}), &mut out);
        assert!(out.is_empty());
    }

    /// A deck the frame cannot build (a hostile polygon) still gets its row: the height and the top
    /// stay finite, the ledger is null and every list is empty rather than a NaN.
    #[test]
    fn decks_row_of_a_deck_the_frame_cannot_build() {
        let mut m = model(None);
        m.rooms[0].polygon = vec![Vec2::new(f64::NAN, 0.0); 4];
        let rows = rows(&m);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["height"], json!(0.9));
        assert!(rows[0]["topZ"].as_f64().is_some_and(f64::is_finite));
        assert_eq!(rows[0]["boardDirection"].as_f64(), Some(0.0));
        assert!(rows[0]["ledger"].is_null());
        for key in ["joists", "rims", "beams", "posts", "postGrades"] {
            assert_eq!(rows[0][key], json!([]), "{key}");
        }
    }

    /// Hostile board directions never leak NaN into a row: infinite falls back to the frame's own
    /// direction and a finite 720-degree turn reports 0; every number stays finite.
    #[test]
    fn decks_rows_with_hostile_board_direction_are_finite() {
        for boards in [Some(f64::NAN), Some(f64::INFINITY), Some(720.0)] {
            let rows = rows_of(boards);
            let angle = rows[0]["boardDirection"].as_f64().unwrap_or(f64::NAN);
            assert!(angle.is_finite() && (0.0..180.0).contains(&angle), "{boards:?}: {angle}");
            assert!(rows[0]["postGrades"].as_array().is_some_and(|g| g.iter().all(|v| v.as_f64().is_some_and(f64::is_finite))));
        }
    }
}
