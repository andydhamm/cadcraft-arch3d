#![allow(clippy::unwrap_used)]

use super::*;
use cadcraft_doc::arch::{Level, Opening, Wall};
use serde_json::{Value, json};

fn go(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e:?}"))
}

fn arch(s: &Session) -> ArchModel {
    s.doc().unwrap().arch.clone()
}

fn handles(s: &Session) -> Vec<u64> {
    s.doc().unwrap().arch.walls.iter().filter_map(|w| object_handle("wall", w.id)).map(|h| h.0).collect()
}

fn typed(name: &str, thickness: f64) -> WallType {
    WallType {
        name: name.into(),
        layers: vec![cadcraft_doc::arch::WallLayer { material: "wood".into(), thickness, ..Default::default() }],
        rules: true,
        ..Default::default()
    }
}

fn storeyed(n: u32) -> ArchModel {
    let levels = (0..n).map(|i| Level { index: i, name: format!("L{i}"), elevation: f64::from(i) * 3.0, ..Level::default() }).collect();
    ArchModel { levels, ..ArchModel::default() }
}

fn wall_on(level: u32, top: Option<u32>) -> Wall {
    Wall { base_level: level, top_level: top, ..Wall::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 0.2) }
}

#[test]
fn a_part_holds_what_is_in_its_walls_and_nothing_else() {
    let mut m = storeyed(1);
    let (a, b) = (m.push_wall(wall_on(0, None)), m.push_wall(Wall { wall_type: "Mine".into(), ..wall_on(0, None) }));
    m.types.push(typed("Mine", 0.2));
    m.types.push(typed("Other", 0.3));
    for host in [a, b] {
        m.push_opening(Opening { host, offset: 2.0, width: 0.9, height: 2.0, ..Opening::default() });
    }
    let part = part_of(&m, &[b]);
    assert_eq!((part.walls.len(), part.openings.len(), part.openings[0].host), (1, 1, b));
    assert_eq!(part.types.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Mine"]);
    assert!(part_of(&m, &[]).walls.is_empty());
}

#[test]
fn the_lowest_storey_copied_comes_on_the_current_one() {
    let mut from = storeyed(3);
    from.push_wall(wall_on(1, None));
    from.push_wall(wall_on(2, None));
    let part = part_of(&from, &from.walls.iter().map(|w| w.id).collect::<Vec<_>>());
    let mut to = storeyed(3);
    to.plan_level = Some(0);
    assert_eq!(storeys(&to, &part).unwrap().into_iter().collect::<Vec<_>>(), [(1, 0), (2, 1)]);
    to.plan_level = Some(2);
    let e = storeys(&to, &part).unwrap_err();
    assert!(e.contains("add a level"), "{e}");
    // On one storey any drawing takes them.
    let part = part_of(&from, &[from.walls[1].id]);
    assert_eq!(storeys(&storeyed(1), &part).unwrap().get(&2), Some(&0));
}

#[test]
fn another_type_of_the_same_name_gets_a_new_one() {
    let mut m = ArchModel::default();
    m.types.extend([typed("Mine", 0.2), typed("Mine (2)", 0.2)]);
    let part = ArchModel {
        types: vec![
            typed("mine", 0.3),
            WallType { below: Some(cadcraft_doc::arch::BelowPart { wall_type: "mine".into(), height: 0.5 }), ..typed("Over", 0.1) },
        ],
        ..ArchModel::default()
    };
    let names = adopt_types(&mut m, &part).unwrap();
    assert_eq!((names["mine"].as_str(), names["over"].as_str()), ("mine (3)", "Over"));
    assert_eq!(m.wall_type("Over").unwrap().below.as_ref().unwrap().wall_type, "mine (3)");
    // The same again is the same.
    let before = m.types.clone();
    let again = ArchModel { types: vec![typed("Mine", 0.2)], ..ArchModel::default() };
    assert_eq!(adopt_types(&mut m, &again).unwrap()["mine"], "Mine");
    assert_eq!(m.types, before);
    m.types.extend((m.types.len()..MAX_WALL_TYPES).map(|i| typed(&format!("T{i}"), 0.1)));
    let more = ArchModel { types: vec![typed("One more", 0.2)], ..ArchModel::default() };
    assert!(adopt_types(&mut m, &more).unwrap_err().contains("no more fit"));
}

#[test]
fn a_paste_is_one_step_and_what_does_not_fit_changes_nothing() {
    let mut s = Session::new();
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "thickness": 0.2}));
    go(&mut s, "door", json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.05}));
    let of = handles(&s);
    go(&mut s, "copyclip", json!({"handles": of}));
    let before = arch(&s);
    go(&mut s, "pasteclip", json!({"at": [10.0, 5.0]}));
    let after = arch(&s);
    assert_eq!((after.walls.len(), after.openings.len()), (2, 2));
    assert_eq!((after.walls[1].start, after.openings[1].host), (Vec2::new(10.0, 5.0), after.walls[1].id));
    go(&mut s, "undo", json!({}));
    assert!(arch(&s) == before);
    go(&mut s, "redo", json!({}));
    assert!(arch(&s) == after);
    // More than a drawing holds.
    let part = part_of(&before, &[before.walls[0].id]);
    let mut full = before.clone();
    full.walls = vec![before.walls[0].clone(); MAX_WALLS];
    assert!(put(&mut full, &part, Vec2::ZERO).unwrap_err().to_string().contains("at most"));
    assert_eq!(full.walls.len(), MAX_WALLS);
}

#[test]
fn a_cut_takes_the_wall_with_its_door_and_leaves_locked_ones() {
    let mut s = Session::new();
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "thickness": 0.2}));
    go(&mut s, "door", json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.05}));
    let of = handles(&s);
    go(&mut s, "cutclip", json!({"handles": of}));
    assert!(arch(&s).walls.is_empty() && arch(&s).openings.is_empty());
    go(&mut s, "undo", json!({}));
    assert_eq!((arch(&s).walls.len(), arch(&s).openings.len()), (1, 1));
}

#[test]
fn walls_are_no_block() {
    let mut s = Session::new();
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "thickness": 0.2}));
    let of = handles(&s);
    go(&mut s, "copyclip", json!({"handles": of}));
    let e = s.execute("pasteblock", &json!({"at": [0, 0]})).unwrap_err().to_string();
    assert!(e.contains("wall"), "{e}");
}

#[test]
fn a_curved_wall_moves_with_its_centre() {
    let mut s = Session::new();
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "arc": {"through": [2.0, -1.0]}, "thickness": 0.2}));
    let of = handles(&s);
    go(&mut s, "copyclip", json!({"handles": of}));
    go(&mut s, "pasteclip", json!({"at": [0.0, 10.0]}));
    let m = arch(&s);
    let (a, b) = (m.walls[0].curve.as_ref().unwrap(), m.walls[1].curve.as_ref().unwrap());
    let by = m.walls[1].start - m.walls[0].start;
    assert!((b.center[0] - a.center[0] - by.x).abs() < 1e-9 && (b.center[1] - a.center[1] - by.y).abs() < 1e-9);
    assert!(preview(&part_of(&m, &[m.walls[0].id]), &Mat3::translate(Vec2::ZERO)).len() > 2);
}

#[test]
fn a_pasted_wall_keeps_its_paint_and_that_of_what_is_in_it() {
    let mut s = Session::new();
    go(&mut s, "wall", json!({"points": [[0, 0], [4, 0]], "thickness": 0.2}));
    go(&mut s, "wall", json!({"points": [[0, 3], [4, 3]], "thickness": 0.2}));
    go(&mut s, "door", json!({"wall": "w0", "offset": 2.0, "width": 0.9, "height": 2.05}));
    let door = arch(&s).openings[0].id;
    let paint = cadcraft_doc::arch::Paint { material: cadcraft_doc::arch::MaterialRef::parse("color:#aa3311"), ..Default::default() };
    let on = |m: &ArchModel, w: ArchId, o: ArchId| {
        let side = cadcraft_doc::arch::Surface::WallSide { wall: w, side: cadcraft_doc::arch::Side::Right };
        [side, cadcraft_doc::arch::Surface::Casing(o)].map(|f| m.paints.get(&f.key()).cloned())
    };
    {
        let d = s.doc_mut().unwrap();
        let wall = d.arch.walls[0].id;
        for f in [cadcraft_doc::arch::Surface::WallSide { wall, side: cadcraft_doc::arch::Side::Right }, cadcraft_doc::arch::Surface::Casing(door)] {
            d.arch.paints.insert(f.key(), paint.clone());
        }
        d.touch_arch();
    }
    let first = handles(&s)[0];
    go(&mut s, "copyclip", json!({"handles": [first]}));
    go(&mut s, "pasteclip", json!({"at": [10, 10]}));
    let m = arch(&s);
    assert_eq!((m.walls.len(), m.openings.len(), m.paints.len()), (3, 2, 4));
    assert_eq!(on(&m, m.walls[2].id, m.openings[1].id), [Some(paint.clone()), Some(paint)]);
}

#[test]
fn a_paste_that_the_type_here_does_not_fit_is_refused() {
    let mut m = storeyed(1);
    m.types.retain(|t| t.name != "Interior");
    m.types.push(WallType { rules: true, ..typed("Low", 0.3) });
    m.types.push(WallType {
        rules: true,
        below: Some(cadcraft_doc::arch::BelowPart { wall_type: "Low".into(), height: 0.9 }),
        ..typed("Interior", 0.2)
    });
    let mut part = storeyed(1);
    part.push_wall(Wall { wall_type: "interior".into(), height: 0.8, ..wall_on(0, None) });
    let why = put(&mut m, &part, Vec2::ZERO).unwrap_err().to_string();
    assert!(why.contains("0.800") && why.contains("0.900"), "{why}");
}
