use egui::{PointerButton, Pos2};

use super::*;

fn item(group: ProjectGroup, kind: ProjectKind, name: &str, note: &str) -> ProjectItem {
    let (item, name, note) = (ProjectRef { kind, key: name.to_string() }, name.to_string(), note.to_string());
    ProjectItem { item, group, name, note, level: None, open: false, active: false, pinned: false }
}

/// A window with the panel open and a small house in it.
struct Window {
    app: CadApp,
    ctx: egui::Context,
    time: f64,
}

impl Window {
    fn new() -> Self {
        let mut app = CadApp::new(cadcraft_engine::Session::new(), crate::Services::default());
        app.session.new_drawing(false);
        for (command, params) in [
            ("wall", json!({"points": [[4, 2], [12, 2], [12, 8], [4, 8]], "closed": true, "thickness": 0.2, "height": 2.7})),
            ("roomdetect", json!({})),
            ("planview", json!({"name": "Beds", "open": false})),
            ("planview", json!({"name": "Tiles", "open": false})),
            ("elevations", json!({})),
            ("camera", json!({"name": "Front", "kind": "orbit", "azimuth": 200})),
        ] {
            app.run(command, params).unwrap_or_else(|e| panic!("{command}: {e}"));
        }
        app.run("ui.dock", json!({"operation": "open", "panel": "project"})).unwrap();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut window = Window { app, ctx, time: 1.0 };
        for _ in 0..3 {
            window.frame(vec![]);
        }
        window
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.02;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0));
        let raw = egui::RawInput { screen_rect: Some(screen), time: Some(self.time), events, ..Default::default() };
        let app = &mut self.app;
        app.before_input(&self.ctx);
        let mut out = self.ctx.run_ui(raw, |ui| {
            app.logic(ui.ctx());
            app.ui(ui);
        });
        out.textures_delta.clear();
    }

    fn key(&mut self, key: Key) {
        self.chord(key, egui::Modifiers::NONE);
    }

    fn chord(&mut self, key: Key, modifiers: egui::Modifiers) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.frame(vec![event(true)]);
        self.frame(vec![event(false)]);
        self.frame(vec![]);
    }

    fn text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
        self.frame(vec![]);
    }

    fn click(&mut self, item: &str, times: usize) {
        self.time += 2.0;
        let at = self.place(item);
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false].repeat(times) {
            self.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }]);
        }
        self.frame(vec![]);
    }

    fn place(&self, item: &str) -> Pos2 {
        let drawn = &self.app.project.shown.items;
        drawn.iter().find(|(i, _)| i.to_string() == item).unwrap_or_else(|| panic!("{item} is not drawn")).1.center()
    }

    fn tree(&self) -> Value {
        inspect(&self.app)
    }

    fn row(&self, item: &str) -> Value {
        let tree = self.tree();
        tree["rows"].as_array().unwrap().iter().find(|r| r["item"] == item).cloned().unwrap_or(Value::Null)
    }

    fn history(&self) -> Vec<String> {
        self.app.session.log.clone()
    }
}

#[test]
fn the_lines_follow_the_search_and_the_closed_groups() {
    use ProjectGroup::{Cameras, Plans, Sheets, Views};
    let items = [
        item(Plans, ProjectKind::Plan, "Floor Plan", ""),
        item(Plans, ProjectKind::Plan, "Beds", ""),
        item(Views, ProjectKind::View, "Street side", "elevation"),
        item(Views, ProjectKind::View, "Cut A", "section"),
        item(Cameras, ProjectKind::Camera, "Front", "orbit"),
        item(Sheets, ProjectKind::Sheet, "A1", "1 Plans"),
    ];
    let text = |closed: &[ProjectGroup], search: &str| -> Vec<String> {
        let closed = closed.iter().copied().collect();
        let lines = lines(&items, &closed, search);
        let one = |line: &Line| match line {
            Line::Heading { group, count, closed } => format!("{} {count}{}", group.key(), if *closed { " closed" } else { "" }),
            Line::Item(item) => item.name.clone(),
        };
        lines.iter().map(one).collect()
    };
    let all = ["plans 2", "Floor Plan", "Beds", "views 2", "Street side", "Cut A", "cameras 1", "Front", "sheets 1", "A1"];
    assert_eq!(text(&[], ""), all);
    assert_eq!(text(&[], "  "), all);
    assert_eq!(text(&[Views, Sheets], ""), ["plans 2", "Floor Plan", "Beds", "views 2 closed", "cameras 1", "Front", "sheets 1 closed"]);
    // In the name, in the note, every word, whatever the case; what has no hit goes, and a closed group is open.
    assert_eq!(text(&[Views], "ELEV"), ["views 1", "Street side"]);
    assert_eq!(text(&[], "street elev"), ["views 1", "Street side"]);
    assert_eq!(text(&[], "plan"), ["plans 1", "Floor Plan", "sheets 1", "A1"]);
    assert!(text(&[], "street section").is_empty());
    // The note as it is shown, and as the commands call it.
    crate::i18n::with_language("uk", || {
        assert_eq!(text(&[], "розріз"), ["views 1", "Cut A"]);
        assert_eq!(text(&[], "section"), ["views 1", "Cut A"]);
    });
    assert!(lines(&[], &BTreeSet::new(), "").is_empty());
}

/// Every word the program itself puts behind a name has a translation.
#[test]
fn the_notes_of_the_program_are_translated() {
    use cadcraft_doc::arch::{ScheduleKind, ViewKind};
    let views = [ViewKind::Elevation, ViewKind::Section, ViewKind::Interior].map(|k| (ProjectKind::View, k.key()));
    let tables = [ScheduleKind::Door, ScheduleKind::Window, ScheduleKind::Cabinet, ScheduleKind::Room, ScheduleKind::Electrical]
        .into_iter()
        .chain([ScheduleKind::Fixture, ScheduleKind::Sheet, ScheduleKind::Legend, ScheduleKind::Material, ScheduleKind::Demolition])
        .map(|k| (ProjectKind::Schedule, k.key()));
    let cameras = ["orbit", "full", "overview"].map(|k| (ProjectKind::Camera, k));
    for (kind, word) in views.into_iter().chain(tables).chain(cameras) {
        let item = item(ProjectGroup::Views, kind, "x", word);
        for language in ["uk", "zh"] {
            crate::i18n::with_language(language, || assert_ne!(rows::note(&item), word, "{language}"));
        }
    }
    crate::i18n::with_language("uk", || assert_eq!(rows::note(&item(ProjectGroup::Sheets, ProjectKind::Sheet, "A1", "section")), "section"));
}

#[test]
fn five_hundred_items_draw_only_what_is_in_sight() {
    let mut w = Window::new();
    for n in 0..50 {
        for (command, params) in [
            ("camera", json!({"name": format!("Camera {n:03}"), "kind": "orbit", "azimuth": n})),
            ("planview", json!({"name": format!("Plan {n:03}"), "open": false})),
            ("schedule", json!({"kind": "room", "name": format!("Table {n:03}"), "at": [30, -10 * n]})),
            (
                "section",
                json!({"name": format!("Cut {n:03}"), "from": [5.0 + 0.1 * f64::from(n), 0], "to": [5.0 + 0.1 * f64::from(n), 10], "at": [60, -15 * n]}),
            ),
        ] {
            w.app.session.execute(command, &params).unwrap();
        }
    }
    for n in 0..240 {
        w.app.session.execute("sheet", &json!({"name": format!("Sheet {n:03}"), "view": "Floor Plan", "scale": 100})).unwrap();
    }
    w.app.session.execute("layout.set", &json!({"name": "Model"})).unwrap();
    w.frame(vec![]);
    let (tree, drawn) = (w.tree(), w.app.project.shown.items.len());
    assert!(tree["rows"].as_array().unwrap().len() > 450 && (5..=60).contains(&drawn), "{drawn} rows are drawn");
    assert_eq!(tree["rows"].as_array().unwrap().iter().filter(|r| !r["rect"].is_null()).count(), drawn);
    let heights: Vec<f32> = w.app.project.shown.items.windows(2).map(|p| p[1].1.top() - p[0].1.top()).collect();
    assert!(heights.iter().all(|h| (h - ROW).abs() < 0.01 || (h - 2.0 * ROW).abs() < 0.01), "{heights:?}");
    // The last one comes into sight by the keyboard, and the time of every frame is taken.
    w.click("plan:Beds", 1);
    w.key(Key::End);
    let last = w.tree()["rows"].as_array().unwrap().last().cloned().unwrap();
    assert!(last["rect"].is_array() && w.tree()["focused"] == last["item"], "{last}");
    assert!(w.tree()["openMs"].as_f64().unwrap() > 0.0 && w.tree()["worstMs"].as_f64().unwrap() > 0.0);
    w.key(Key::Home);
    w.key(Key::PageDown);
    assert!(w.app.project.index > 10 && w.app.project.index < 60, "a page further: {}", w.app.project.index);
}

#[test]
fn a_double_click_opens_and_a_click_does_not() {
    let mut w = Window::new();
    let revision = w.app.session.state().unwrap().revision;
    w.click("plan:Beds", 1);
    assert_eq!((w.row("plan:Beds")["active"].clone(), w.tree()["focused"].clone()), (json!(false), json!("plan:Beds")));
    assert_eq!(w.app.session.state().unwrap().revision, revision, "a click does nothing to the drawing");
    w.click("plan:Beds", 2);
    assert_eq!(w.row("plan:Beds")["active"], true);
    assert!(w.history().iter().any(|l| l == r#"project.open {"item":"plan:Beds"}"#), "{:?}", w.history());
    assert!(!w.app.ui.show_three_d);
    w.click("camera:Front", 2);
    assert!(w.app.ui.show_three_d, "a camera needs the 3D view");
    // A heading closes and opens with one click.
    let group = |w: &Window| w.app.project.shown.headings.iter().find(|(g, _)| *g == ProjectGroup::Plans).unwrap().1.center();
    for closed in [true, false] {
        w.time += 2.0;
        let pos = group(&w);
        for pressed in [true, false] {
            w.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() },
            ]);
        }
        w.frame(vec![]);
        assert_eq!(w.row("plan:Beds").is_null(), closed);
    }
}

#[test]
fn the_arrows_walk_and_enter_opens() {
    let mut w = Window::new();
    w.click("plan:Beds", 1);
    w.key(Key::ArrowDown);
    assert_eq!(w.tree()["focused"], "plan:Tiles");
    w.key(Key::Enter);
    assert!(w.row("plan:Tiles")["active"] == true && w.tree()["focused"] == "plan:Tiles");
    // Left goes to the heading, closes it, and Right opens it again.
    w.key(Key::ArrowLeft);
    assert_eq!(w.app.project.at, Some(Spot::Heading(ProjectGroup::Plans)));
    w.key(Key::ArrowLeft);
    assert!(w.row("plan:Beds").is_null());
    w.key(Key::ArrowRight);
    while w.tree()["focused"] != "plan:Beds" {
        let before = w.app.project.index;
        w.key(Key::ArrowDown);
        assert_eq!(w.app.project.index, before + 1, "{}", w.tree()["rows"]);
    }
    // What is deleted hands the keyboard to what took its place, and Undo is the drawing's.
    w.key(Key::Delete);
    assert!(w.row("plan:Beds").is_null());
    assert_eq!(w.tree()["focused"], "plan:Tiles");
    w.chord(Key::Z, egui::Modifiers::COMMAND);
    assert_eq!(w.row("plan:Beds")["name"], "Beds", "one step back brings it back");
    assert_eq!(w.tree()["focused"], "plan:Tiles", "and the tree keeps the keyboard");
    // A group closed over the item gives it to the heading.
    w.app.project.closed.insert(ProjectGroup::Plans);
    w.frame(vec![]);
    assert_eq!(w.app.project.at, Some(Spot::Heading(ProjectGroup::Plans)));
    // Another drawing takes it away.
    w.app.session.new_drawing(false);
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(w.tree()["focused"].is_null());
}

#[test]
fn a_new_item_is_there_in_the_next_frame() {
    let mut w = Window::new();
    assert!(w.row("camera:Yard").is_null());
    w.app.session.execute("camera", &json!({"name": "Yard", "kind": "orbit", "azimuth": 5})).unwrap();
    w.frame(vec![]);
    assert!(w.app.project.shown.items.iter().any(|(i, _)| i.to_string() == "camera:Yard"), "drawn, not only listed");
    w.app.session.execute("camera.delete", &json!({"name": "Yard"})).unwrap();
    w.frame(vec![]);
    assert!(!w.app.project.shown.items.iter().any(|(i, _)| i.to_string() == "camera:Yard"));
    // Behind another tab nothing of it is drawn, and it says so.
    w.app.run("ui.dock", json!({"operation": "open", "panel": "properties"})).unwrap();
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(w.tree()["rect"].is_null() && w.tree()["drawn"] == 0);
    w.app.run("ui.dock", json!({"operation": "close", "panel": "project"})).unwrap();
    assert!(w.tree().is_null());
}

#[test]
fn keys_of_the_tree_do_not_reach_the_command_line() {
    let mut w = Window::new();
    let typed = |w: &Window| w.app.cmd.buffer.clone();
    w.click("plan:Beds", 1);
    let history = w.app.cmd.expanded;
    w.key(Key::F2);
    assert_eq!(w.app.cmd.expanded, history, "F2 is the command history elsewhere");
    w.text("el");
    w.text("ev");
    assert_eq!((typed(&w), w.tree()["search"].clone()), (String::new(), json!("elev")));
    let rows = w.tree()["rows"].as_array().unwrap().iter().map(|r| r["note"].clone()).collect::<Vec<_>>();
    assert!(!rows.is_empty() && rows.iter().all(|n| n == "elevation"), "{rows:?}");
    // The first Escape clears the search, the second gives the keyboard back.
    w.key(Key::Escape);
    assert!(w.tree()["search"] == "" && crate::framework::widget_has_keyboard(&w.ctx));
    w.key(Key::Escape);
    assert!(!crate::framework::widget_has_keyboard(&w.ctx));
    // One in the tree does, too, and what is typed then is a command.
    w.click("plan:Beds", 1);
    assert!(crate::framework::widget_has_keyboard(&w.ctx));
    w.key(Key::Escape);
    assert!(!crate::framework::widget_has_keyboard(&w.ctx) && w.tree()["focused"].is_null());
    w.text("li");
    assert_eq!((typed(&w), w.tree()["search"].clone()), ("li".to_string(), json!("")));
}
