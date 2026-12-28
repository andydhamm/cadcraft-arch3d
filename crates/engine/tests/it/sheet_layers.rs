//! What a sheet shows does not depend on the plan view that is open: in drawings that other programs saved, after a saved
//! copy of the layers came back, and for the commands that work on the sheet.

use cadcraft_doc::arch::{ArchModel, LAYER_ELEV_PATTERN, LAYER_TITLE};
use cadcraft_doc::{Block, Common, Drawing, Entity, EntityKind, Handle, Insert, LayerState, Line, Space};
use cadcraft_engine::Session;
use cadcraft_geom::{Vec2, Vec3};
use serde_json::{Value, json};

use super::arch_view_layers::{go, house, layer, noted, noted_drawn, sheet};

const VIEWS: [&str; 9] =
    ["Working", "Floor Plan", "Electrical", "Reflected Ceiling", "Roof Plan", "Kitchen & Bath", "Site", "Framing Plan", "Roof Framing Plan"];

fn paper() -> Space {
    Space::Paper("Elevations".into())
}

/// `d` without anything that says what plan views changed: how a program that knows nothing of it saves the drawing.
fn unrecorded(d: &Drawing) -> Drawing {
    let without = |v: &mut Value| {
        let o = v.as_object_mut().unwrap();
        o.retain(|k, _| !k.starts_with("plan_layers"));
    };
    let mut out = d.clone();
    let mut arch = serde_json::to_value(&d.arch).unwrap();
    without(&mut arch);
    out.arch = serde_json::from_value::<ArchModel>(arch).unwrap();
    out.layer_states = d
        .layer_states
        .iter()
        .map(|st| {
            let mut st = serde_json::to_value(st).unwrap();
            without(&mut st);
            serde_json::from_value::<LayerState>(st).unwrap()
        })
        .collect();
    out
}

/// A session of `d` saved as a file of this kind and opened again.
fn reopened(d: &Drawing, ext: &str) -> Session {
    cadcraft_io::dwg_worker::allow_in_process();
    let name = format!("house.{ext}");
    let bytes = cadcraft_io::write(d, &name).unwrap();
    let mut s = Session::new();
    s.open_drawing(cadcraft_io::read(&bytes, &name).unwrap(), "house", None);
    s
}

/// All that is plotted on the sheet, line for line.
fn plotted(s: &Session) -> String {
    let l = sheet(s.doc().unwrap());
    format!("{:?} {:?} {:?} {:?}", l.prims, l.verts, l.tris, l.prim_layers)
}

fn close_all(s: &mut Session) {
    while s.doc().unwrap().arch.active_plan_view.is_some() {
        go(s, "planview.close", json!({}));
    }
}

/// A drawing saved with a plan view open by a program without these records shows everything on its sheets, whichever plan
/// it is, and so it does under the next one and with none.
#[test]
fn a_drawing_saved_without_records_shows_all_of_its_sheets() {
    let (mut s, handles) = noted();
    go(&mut s, "framing", json!({"enabled": true}));
    for view in VIEWS {
        go(&mut s, "planview.open", json!({"name": view}));
        let all = sheet(s.doc().unwrap()).prims.len();
        for ext in ["dxf", "dwg"] {
            let mut back = reopened(&unrecorded(s.doc().unwrap()), ext);
            let at = |s: &Session, when: &str| {
                assert_eq!(sheet(s.doc().unwrap()).prims.len(), all, "{view} {ext}, {when}");
                assert_eq!(noted_drawn(s, handles), [true; 2], "{view} {ext}, {when}");
            };
            at(&back, "as opened");
            go(&mut back, "planview.open", json!({"name": "Working"}));
            at(&back, "Working open");
            go(&mut back, "undo", json!({}));
            at(&back, "undone");
            // Saved here it says what it is, and once more after another program had it.
            let again = reopened(back.doc().unwrap(), ext);
            at(&again, "saved again");
            at(&reopened(&unrecorded(again.doc().unwrap()), ext), "saved by the other program again");
            close_all(&mut back);
            at(&back, "closed");
        }
    }
}

/// What one turned off oneself is off still where the plan view shows it, and where the file says so.
#[test]
fn ones_own_choice_in_a_drawing_without_records_stays_where_it_can_be_told() {
    let all = sheet(house().doc().unwrap()).prims.len();
    for view in ["Working", "Floor Plan", "Electrical", "Kitchen & Bath"] {
        let mut s = house();
        go(&mut s, "planview.open", json!({"name": view}));
        go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
        go(&mut s, "layer.set", json!({"name": "A-ELEV", "transparency": 40}));
        let back = reopened(&unrecorded(s.doc().unwrap()), "dxf");
        assert!(sheet(back.doc().unwrap()).prims.len() < all, "{view}");
        let shown = back.doc().unwrap().shown_in(&paper()).layer("A-ELEV").unwrap().transparency;
        assert_eq!(shown, 40, "{view}");
    }
    for view in VIEWS {
        let mut s = house();
        go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
        go(&mut s, "planview.open", json!({"name": view}));
        for ext in ["dxf", "dwg"] {
            assert!(sheet(reopened(s.doc().unwrap(), ext).doc().unwrap()).prims.len() < all, "{view} {ext}: with its records");
        }
    }
    // One that no plan view is open in is as its layer list says.
    let mut s = house();
    go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
    assert!(reopened(s.doc().unwrap(), "dxf").doc().unwrap().arch.plan_layers.is_empty());
}

/// Save the layers in this way and bring them back.
fn save_and_restore(s: &mut Session, how: &str, saved: impl Fn(&mut Session)) {
    if how == "view" {
        go(s, "view", json!({"option": "save", "name": "V", "layerSnapshot": true}));
        saved(s);
        go(s, "view", json!({"option": "restore", "name": "V"}));
    } else {
        go(s, "layerstate.save", json!({"name": "V"}));
        saved(s);
        go(s, "layerstate.restore", json!({"name": "V"}));
    }
}

/// A named view and a layer state keep what the plan view had changed with their copy of the layers. The sheet is as it was
/// when they come back, under the same plan view, under another and with none, also from a file and from one of a program
/// that keeps no such record.
#[test]
fn a_saved_copy_of_the_layers_leaves_the_sheets_as_they_were() {
    let others: [(&str, fn(&mut Session)); 4] = [
        ("at once", |_| ()),
        ("under another plan view", |s| go(s, "planview.open", json!({"name": "Site"}))),
        ("with none", close_all),
        ("from a program without records", |s| *s.doc_mut().unwrap() = unrecorded(s.doc().unwrap())),
    ];
    for view in ["Framing Plan", "Roof Plan", "Reflected Ceiling", "Electrical"] {
        for how in ["view", "layerstate"] {
            for (when, between) in others {
                let (mut s, handles) = noted();
                go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
                let before = sheet(s.doc().unwrap()).prims.len();
                go(&mut s, "planview.open", json!({"name": view}));
                let title = layer(&s, LAYER_TITLE);
                save_and_restore(&mut s, how, between);
                let at = |s: &Session, now: &str| {
                    let n = sheet(s.doc().unwrap()).prims.len();
                    // Without the records nobody can tell that the pattern was one's own choice, if the view hides it too.
                    assert!(n == before || (when.contains("without") && n > before), "{view}, {how} {when}, {now}: {n} {before}");
                    assert_eq!(noted_drawn(s, handles), [true; 2], "{view}, {how} {when}, {now}");
                };
                at(&s, "restored");
                assert_eq!(layer(&s, LAYER_TITLE), title, "the plan has its layers back: {view}, {how} {when}");
                go(&mut s, "planview.open", json!({"name": "Working"}));
                at(&s, "Working open");
                close_all(&mut s);
                at(&s, "closed");
            }
        }
    }
}

/// So it is after the drawing was saved and opened, in both kinds of file and also in one that another program saved.
#[test]
fn a_saved_copy_keeps_the_records_in_a_file() {
    for ext in ["dxf", "dwg"] {
        let (mut s, handles) = noted();
        go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
        let before = sheet(s.doc().unwrap()).prims.len();
        go(&mut s, "planview.open", json!({"name": "Framing Plan"}));
        go(&mut s, "layerstate.save", json!({"name": "mine"}));
        go(&mut s, "view", json!({"option": "save", "name": "V", "layerSnapshot": true}));
        close_all(&mut s);
        let states = s.doc().unwrap().layer_states.clone();
        let kept = reopened(s.doc().unwrap(), ext);
        assert_eq!(kept.doc().unwrap().layer_states, states, "{ext}");
        for (cmd, p) in [("layerstate.restore", json!({"name": "mine"})), ("view", json!({"option": "restore", "name": "V"}))] {
            let mut back = reopened(s.doc().unwrap(), ext);
            go(&mut back, cmd, p.clone());
            assert_eq!((sheet(back.doc().unwrap()).prims.len(), noted_drawn(&back, handles)), (before, [true; 2]), "{ext} {cmd}");
            let mut old = reopened(&unrecorded(s.doc().unwrap()), ext);
            go(&mut old, cmd, p);
            assert_eq!((sheet(old.doc().unwrap()).prims.len() >= before, noted_drawn(&old, handles)), (true, [true; 2]), "{ext} {cmd}");
        }
    }
}

/// A layer state of one's own hides on the sheets what it hides, with or without a plan view having been open.
#[test]
fn a_layer_state_of_ones_own_counts_on_the_sheets() {
    for old in [false, true] {
        let (mut s, handles) = noted();
        go(&mut s, "layer.set", json!({"name": "NOTES", "on": false}));
        go(&mut s, "layer.set", json!({"name": LAYER_ELEV_PATTERN, "on": false}));
        let without = sheet(s.doc().unwrap()).prims.len();
        go(&mut s, "layerstate.save", json!({"name": "mine"}));
        go(&mut s, "layon", json!({}));
        if old {
            *s.doc_mut().unwrap() = unrecorded(s.doc().unwrap());
        }
        go(&mut s, "planview.open", json!({"name": "Roof Plan"}));
        assert_eq!(noted_drawn(&s, handles), [true; 2]);
        go(&mut s, "layerstate.restore", json!({"name": "mine"}));
        assert_eq!((noted_drawn(&s, handles), sheet(s.doc().unwrap()).prims.len()), ([false; 2], without), "old {old}");
    }
}

/// [`noted`] with a square in a block on the layer of the notes, from (100, 100) to (200, 200) on the sheet, and two lines
/// that run through it and up to it.
fn framed() -> (Session, [Handle; 3]) {
    let (mut s, _) = noted();
    let d = s.doc_mut().unwrap();
    let on_notes = Common { layer: "NOTES".into(), ..Default::default() };
    let line = |a: (f64, f64), b: (f64, f64)| EntityKind::Line(Line { a: Vec3::new(a.0, a.1, 0.0), b: Vec3::new(b.0, b.1, 0.0) });
    let mut square = Block::new("SQUARE");
    let corners = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];
    for (i, a) in corners.into_iter().enumerate() {
        let handle = Handle(0xE10 + u64::try_from(i).unwrap());
        square.entities.push(Entity { common: on_notes.clone(), ..Entity::new(handle, line(a, corners[(i + 1) % 4])) });
    }
    d.blocks.insert("SQUARE".into(), std::sync::Arc::new(square));
    let placed = Insert { block: "SQUARE".into(), insert: Vec3::new(100.0, 100.0, 0.0), ..Default::default() };
    let through = d.add(&paper(), Common::default(), line((50.0, 120.0), (250.0, 120.0))).unwrap();
    let short = d.add(&paper(), Common::default(), line((50.0, 140.0), (90.0, 140.0))).unwrap();
    let square = d.add(&paper(), Common::default(), EntityKind::Insert(placed)).unwrap();
    go(&mut s, "layer.current", json!({"name": "0"}));
    (s, [square, through, short])
}

/// A captured plan view that freezes the layer of the notes and that of the title block, beside those that turn them off.
fn with_freezing_view(s: &mut Session) {
    let set = |s: &mut Session, frozen: bool| {
        for l in ["NOTES", LAYER_TITLE] {
            go(s, "layer.set", json!({"name": l, "frozen": frozen}));
        }
    };
    set(s, true);
    go(s, "planview", json!({"name": "Freezing", "layers": {"capture": true}, "annotation": {"layer": "0"}}));
    go(s, "planview.close", json!({}));
    set(s, false);
}

/// Commands on a sheet see what the sheet shows, whatever plan view is open: they do the same as with none.
#[test]
fn commands_on_a_sheet_do_what_they_do_without_a_plan_view() {
    let hex = |h: Handle| h.hex();
    type Command = fn([String; 3]) -> (&'static str, Value);
    let commands: [Command; 13] = [
        |[_, _, short]| ("extend", json!({"handle": short, "pick": [88, 140]})),
        |[_, through, _]| ("trim", json!({"handle": through, "pick": [150, 120]})),
        |_| ("trim", json!({"fence": [[150, 110], [150, 130]]})),
        |_| ("entities", json!({"window": [[90, 90], [210, 210]], "crossing": true, "brief": true})),
        |_| ("entities", json!({"window": [[199, 150], [201, 160]], "crossing": true, "brief": true})),
        |[square, ..]| ("zoom", json!({"mode": "object", "handles": [square]})),
        |_| ("zoom", json!({"mode": "extents"})),
        |_| ("getvar", json!({"name": "EXTMIN"})),
        |_| ("getvar", json!({"name": "EXTMAX"})),
        |[square, ..]| ("properties", json!({"handles": [square]})),
        |_| ("hatch", json!({"points": [[150, 170]], "pattern": "SOLID"})),
        |[square, ..]| ("arraypolar", json!({"handles": [square], "center": [300, 300], "items": 4, "rotate": false})),
        |[square, ..]| ("copyclip", json!({"handles": [square]})),
    ];
    // What the command says, what the sheet holds then, what the view shows and where the clipboard has its base.
    let done = |view: Option<&str>, command: Command| {
        let (mut s, handles) = framed();
        with_freezing_view(&mut s);
        if let Some(v) = view {
            go(&mut s, "planview.open", json!({"name": v}));
        }
        go(&mut s, "layer.current", json!({"name": "0"}));
        go(&mut s, "layout.set", json!({"name": "Elevations"}));
        let (cmd, p) = command(handles.map(hex));
        let said = s.execute(cmd, &p).map_err(|e| e.to_string());
        let kinds: Vec<String> = s.doc().unwrap().space(&paper()).unwrap().iter().map(|e| format!("{:?}", e.kind)).collect();
        let shown = go(&mut s, "view.get", json!({}));
        (cmd, format!("{said:?}"), kinds, shown, s.clipboard_base)
    };
    for command in commands {
        let plain = done(None, command);
        assert!(plain.1.starts_with("Ok"), "{plain:?}");
        for view in ["Roof Plan", "Framing Plan", "Freezing"] {
            assert_eq!(done(Some(view), command), plain, "{view}");
        }
    }
}

/// The bubble of a multileader on a sheet without blocks can be picked under a plan view that hides its layer.
#[test]
fn the_bubble_of_a_multileader_can_be_picked_on_the_sheet() {
    use cadcraft_engine::select::pick;
    let (mut s, _) = noted();
    let d = s.doc_mut().unwrap();
    let blocks: Vec<Handle> =
        d.space(&paper()).unwrap().iter().filter(|e| matches!(e.kind, EntityKind::Insert(_) | EntityKind::Table(_))).map(|e| e.handle).collect();
    for h in blocks {
        d.remove_entity(h);
    }
    let bubble = Insert { block: "STAMP".into(), insert: Vec3::new(300.0, 300.0, 0.0), ..Default::default() };
    let note = cadcraft_doc::MLeader {
        leaders: vec![vec![Vec3::new(250.0, 250.0, 0.0)]],
        landing: Vec3::new(290.0, 300.0, 0.0),
        dogleg: 0.0,
        text: None,
        style: "Standard".into(),
        arrow_size: 2.0,
        spline: false,
        block: Some(bubble),
    };
    let note = d.add(&paper(), Common::default(), EntityKind::MLeader(note)).unwrap();
    for view in [None, Some("Roof Plan")] {
        if let Some(v) = view {
            go(&mut s, "planview.open", json!({"name": v}));
        }
        assert_eq!(pick(s.doc().unwrap(), &paper(), Vec2::new(305.0, 300.0), 0.5), Some(note), "{view:?}");
    }
}

/// What one draws on a sheet with a framing plan open lies on the layer of the frame's sizes, and is there to be seen.
#[test]
fn a_line_drawn_on_a_sheet_is_seen_under_every_plan_view() {
    for view in VIEWS {
        let mut s = house();
        go(&mut s, "planview.open", json!({"name": view}));
        go(&mut s, "layout.set", json!({"name": "Elevations"}));
        go(&mut s, "line", json!({"points": [[100, 320], [500, 320]]}));
        let d = s.doc().unwrap();
        let line = d.space(&paper()).unwrap().iter().last().unwrap().handle;
        assert!(sheet(d).prims.iter().any(|p| p.handle == line), "{view}: on {}", d.entity(line).unwrap().common.layer);
    }
}

/// An object that a sheet shows is to be seen in the drawing it is copied into, and on the new layer it is copied to.
#[test]
fn a_copy_of_what_a_sheet_shows_is_visible() {
    let (mut s, [line, _]) = noted();
    go(&mut s, "planview.open", json!({"name": "Roof Plan"}));
    go(&mut s, "layout.set", json!({"name": "Elevations"}));
    go(&mut s, "copyclip", json!({"handles": [line.hex()]}));
    go(&mut s, "layer.current", json!({"name": "NOTES"}));
    let r = s.execute("copytolayer", &json!({"handles": [line.hex()], "layer": "COPIES"})).unwrap();
    let copy = Handle::parse_hex(r["handles"][0].as_str().unwrap()).unwrap();
    let d = s.doc().unwrap();
    assert_eq!((d.is_visible(d.entity(copy).unwrap()), &r["hidden"]), (true, &json!(false)));
    go(&mut s, "new", json!({"metric": true}));
    go(&mut s, "pasteclip", json!({"at": [0, 0]}));
    let d = s.doc().unwrap();
    let pasted = d.model.iter().last().unwrap();
    assert_eq!((pasted.common.layer.as_str(), d.is_visible(pasted)), ("NOTES", true));
}

/// The Electrical view fades the plan and not the sheets, also one that somebody edited.
#[test]
fn an_edited_electrical_view_does_not_fade_the_sheets() {
    let (mut s, _) = noted();
    go(&mut s, "planview.edit", json!({"name": "Electrical", "layers": {"rules": [{"pattern": "E-*", "on": true}]}}));
    let before = plotted(&s);
    go(&mut s, "view.electrical", json!({}));
    assert_eq!(layer(&s, "NOTES"), (true, 70));
    let d = s.doc().unwrap();
    assert!(["NOTES", LAYER_TITLE, "A-ELEV"].iter().all(|l| d.shown_in(&paper()).layer(l).unwrap().transparency == 0));
    go(&mut s, "planview.close", json!({}));
    assert_eq!(sheet(s.doc().unwrap()).prims.len(), {
        let (s, _) = noted();
        sheet(s.doc().unwrap()).prims.len()
    });
    assert!(!before.is_empty());
}
