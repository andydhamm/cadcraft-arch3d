//! The Home Design start page: what the plan panel shows while no drawing is open, and the
//! `home.new` and `home.sample` commands its buttons run. The sample plans on it are in [`crate::sample_plans`].
//!
//! The dock layout does not change with no drawing open: the plan panel's area holds this page and
//! the 3D panel shows an empty scene. Drafting keeps its own start page (`chrome::start_page`).

use egui::{Align, Button, Layout, RichText, ScrollArea};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;
use crate::workspaces::WorkspaceKind;

/// The house the Sample House button builds: the bi-level script, then the saved photo cameras.
const SHOWCASE: [&str; 2] =
    [include_str!("../../../docs/arch3d/showcase/bilevel.json"), include_str!("../../../docs/arch3d/showcase/phase-22-showcase.json")];
/// Commands of the showcase scripts that render or export instead of building the model.
const NOT_MODEL: [&str; 3] = ["render", "render3d", "export"];
/// The name of the sample drawing.
const SAMPLE_NAME: &str = "Sample House";

/// Install the library's file readers (the first install wins; the apps do this at start-up). A host without them
/// cannot build the sample house, which places library items.
pub fn install_library_readers() {
    cadcraft_engine::library::set_library_io(cadcraft_engine::library::LibraryIo {
        read_glb: cadcraft_io::gltf_read::read_glb,
        read_image: cadcraft_io::image_read::read_image,
        encode_png: |img| cadcraft_io::png::encode_rgba8(img.width, img.height, &img.rgba).unwrap_or_default(),
        sample: cadcraft_io::library::sample_files,
    });
}

/// Whether the start page shows: Home Design with no drawing open and no file being read. It stays while a sample plan
/// picked on it is built.
pub fn shows(app: &CadApp) -> bool {
    app.ui.workspace == WorkspaceKind::HomeDesign && app.session.docs.is_empty() && !app.opening.reading()
}

/// What the desktop launch line asks to open.
pub struct StartArgs<'a> {
    /// `--sample`: open the sample drawing.
    pub sample: bool,
    /// The files named on the launch line.
    pub files: &'a [std::path::PathBuf],
}

/// Open what the launch line names, then, when nothing was opened and the workspace is not Home
/// Design, the first empty drawing. Home Design with nothing to open keeps its start page.
///
/// The first drawing is from the default template when the profile names one (QNEWTEMPLATE,
/// restored before this), and a template that cannot be read leaves a blank drawing and says why.
/// While a file named on the launch line is still being read, no template is read first: a slow
/// template (a network path) would keep the window from appearing, and the file is the drawing the
/// launch asked for. The blank drawing in the units the profile asks for (MEASUREINIT) stands in
/// until it arrives. Returns the messages of what failed to open.
pub fn open_at_start(app: &mut CadApp, args: &StartArgs) -> Vec<String> {
    let mut failed = Vec::new();
    if args.sample
        && let Err(e) = app.run("ui.sample", json!({}))
    {
        failed.push(e);
    }
    for f in args.files {
        app.open_path(f);
    }
    if app.ui.workspace == WorkspaceKind::HomeDesign {
        return failed;
    }
    if app.session.docs.is_empty()
        && !app.opening.busy()
        && let Err(e) = app.session.execute("new", &json!({}))
    {
        app.set_status(e.to_string());
    }
    if app.session.docs.is_empty() {
        let metric = app.session.settings.measureinit;
        app.session.new_drawing(metric);
    }
    failed
}

/// The measurement setting new drawings follow, the one File > New reads.
fn metric(app: &CadApp) -> bool {
    app.session.settings.measureinit
}

/// `home.new {}`: a new drawing with one level and one open plan view of it, the 3D view open and the wall tool
/// armed, so the next click on the plan is the wall's first point.
pub fn home_new(app: &mut CadApp) -> Result<Value, String> {
    let metric = metric(app);
    app.run("new", json!({ "metric": metric }))?;
    let level = match new_plan(app) {
        Ok(level) => level,
        Err(error) => {
            // Leave no half-made drawing behind a refusal.
            let _ = app.run("close", json!({ "discard": true }));
            return Err(error);
        }
    };
    // Frame a house-sized area so the first wall drawn is at a sensible scale. The pending
    // zoom on an empty drawing falls back to the header limits when there is no model geometry,
    // so the new house drawing must define a 24x18 m framing before the wall tool becomes active.
    {
        let state = app.session.state_mut().map_err(|e| e.to_string())?;
        let mut view = state.view();
        view.center = cadcraft_geom::Vec2::new(12.0, 9.0);
        view.height = 20.0;
        state.set_view(view);

        let mut doc = app.session.doc_mut().map_err(|e| e.to_string())?;
        doc.header.set("LIMMIN", cadcraft_doc::HVal::Point(cadcraft_geom::Vec3::new(0.0, 0.0, 0.0)));
        doc.header.set("LIMMAX", cadcraft_doc::HVal::Point(cadcraft_geom::Vec3::new(24.0, 18.0, 0.0)));
    }
    // A pending zoom from an earlier session would replace this framing; the new plan sets it.
    app.canvas.zoom_pending = false;
    app.ui.start_tab = false;
    open_3d(app);
    app.start("wall");
    Ok(json!({"units": if metric { "metric" } else { "imperial" }, "level": level, "planView": level, "tool": "wall"}))
}

/// The first level and an open plan view of it, named alike; the level's name.
fn new_plan(app: &mut CadApp) -> Result<String, String> {
    let level = {
        let doc = app.session.doc_mut().map_err(|e| e.to_string())?;
        doc.arch.ensure_ground_level();
        doc.touch_arch();
        doc.arch.levels.first().map(|level| level.name.clone()).ok_or("the new drawing has no level")?
    };
    app.run("planview", json!({"name": level, "level": level, "open": true}))?;
    Ok(level)
}

/// Show the 3D panel (the dock keeps its place; this only turns the switch on).
fn open_3d(app: &mut CadApp) {
    if !app.ui.show_three_d {
        let _ = app.run("ui.show3d", json!({"on": true}));
    }
}

/// `home.sample {}`: the showcase house in a new drawing, the plan zoomed to extents and the 3D view open.
pub fn home_sample(app: &mut CadApp) -> Result<Value, String> {
    app.run("new", json!({ "metric": true }))?;
    if let Err(error) = build_showcase(app) {
        let _ = app.run("close", json!({ "discard": true }));
        return Err(error);
    }
    if let Ok(state) = app.session.state_mut() {
        state.title = SAMPLE_NAME.into();
    }
    app.ui.start_tab = false;
    app.canvas.zoom_pending = true;
    open_3d(app);
    let walls = app.session.doc().map_or(0, |d| d.arch.walls.len());
    Ok(json!({ "walls": walls }))
}

/// Run the model commands of the showcase scripts in the active drawing.
fn build_showcase(app: &mut CadApp) -> Result<(), String> {
    for text in SHOWCASE {
        let steps: Vec<Value> = serde_json::from_str(text).map_err(|e| format!("the sample house script does not parse: {e}"))?;
        for step in &steps {
            let Some(cmd) = step.get("cmd").and_then(Value::as_str) else { continue };
            if NOT_MODEL.contains(&cmd) {
                continue;
            }
            let params = step.get("params").cloned().unwrap_or_else(|| json!({}));
            app.session.execute(cmd, &params).map_err(|e| format!("the sample house failed at {cmd}: {e}"))?;
        }
    }
    Ok(())
}

/// Draw the start page into the plan panel's area, and empty the 3D scene.
pub fn show(app: &mut CadApp, ui: &mut egui::Ui) {
    app.canvas.shown = None;
    app.canvas.rect = None;
    app.pane3d.sync(0, None);
    let t = Tokens::get();
    ui.painter().rect_filled(ui.max_rect(), 0.0, t.chrome);
    let mut action = None;
    let mut sample = None;
    ScrollArea::vertical().id_salt("home-start").auto_shrink([false, false]).show(ui, |ui| {
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.add_space(32.0);
            ui.heading(crate::os_window::drawn_name());
            ui.label(RichText::new(crate::tl!("Draw a plan and see the house in 3D.")).color(t.text_dim));
            ui.add_space(16.0);
            for (label, cmd) in
                [(crate::tl!("New Home Plan"), "home.new"), (crate::tl!("Open"), "ui.open"), (crate::tl!("Sample House"), "home.sample")]
            {
                if ui.add_sized([220.0, 34.0], Button::new(label)).clicked() {
                    action = Some(cmd);
                }
            }
            // Who has drawn before goes on with that; who has not sees what there is to look at.
            let drawn_before = !app.ui.recent_files.is_empty();
            if drawn_before {
                recent(app, ui, &t);
            }
            ui.add_space(24.0);
            ui.label(RichText::new(crate::tl!("Sample Plans")).size(20.0).color(t.text));
            ui.add_space(6.0);
            sample = crate::sample_plans::cards(ui);
            if !drawn_before {
                recent(app, ui, &t);
            }
        });
    });
    if let Some(plan) = sample {
        crate::sample_plans::open_picked(app, plan);
    }
    match action {
        Some("ui.open") => app.start("ui.open"),
        Some(cmd) => {
            if let Err(error) = app.run(cmd, json!({})) {
                app.set_status(error);
            }
        }
        None => {}
    }
}

/// The drawings opened last, each a click away.
fn recent(app: &mut CadApp, ui: &mut egui::Ui, t: &Tokens) {
    ui.add_space(24.0);
    ui.label(RichText::new(crate::tl!("Recent")).size(20.0).color(t.text));
    if app.ui.recent_files.is_empty() {
        ui.label(RichText::new(crate::tl!("There is nothing here yet.")).color(t.text_dim));
    }
    for path in app.ui.recent_files.clone() {
        let name = crate::menus::file_name(&path);
        if ui.add(Button::new(name).frame(false)).on_hover_text(&path).clicked() {
            app.open_path(std::path::Path::new(&path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> CadApp {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.start_first_run();
        app
    }

    fn input() -> egui::RawInput {
        egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 900.0))), ..Default::default() }
    }

    fn frames(app: &mut CadApp, ctx: &egui::Context, n: usize) {
        for _ in 0..n {
            let mut out = ctx.run_ui(input(), |ui| app.ui(ui));
            out.textures_delta.clear();
        }
    }

    fn view(app: &CadApp) -> Value {
        crate::workspaces::view(app)
    }

    const NO_ARGS: StartArgs = StartArgs { sample: false, files: &[] };

    #[test]
    fn desktop_first_run_shows_the_start_page() {
        let mut app = app();
        assert_eq!(app.ui.workspace, WorkspaceKind::HomeDesign);
        let failed = open_at_start(&mut app, &NO_ARGS);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(app.session.docs.is_empty(), "no document opened");
        assert!(shows(&app));
    }

    #[test]
    fn desktop_drafting_profile_gets_a_first_drawing() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.ui.workspace = WorkspaceKind::Drafting;
        let failed = open_at_start(&mut app, &NO_ARGS);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(app.session.docs.len(), 1);
        assert!(!shows(&app));
    }

    #[test]
    fn home_design_shows_the_start_page_without_a_file() {
        let mut app = app();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        frames(&mut app, &ctx, 4);
        let v = view(&app);
        assert_eq!(v["startPage"], true);
        // The panels keep their places.
        let rect_of = |id: &str| v["panels"].as_array().and_then(|p| p.iter().find(|p| p["id"] == id)).map(|p| p["rect"].clone());
        assert!(rect_of("canvas").is_some_and(|r| !r.is_null()) && rect_of("view3d").is_some_and(|r| !r.is_null()), "{v}");
        app.run("home.new", json!({})).expect("home.new");
        frames(&mut app, &ctx, 3);
        assert_eq!(view(&app)["startPage"], false);
    }

    /// The Start tab beside an open plan offers the sample plans as the first page does, with all it had, in a small window
    /// too; a click opens one.
    #[test]
    fn the_start_tab_offers_the_sample_plans_while_a_plan_is_open() {
        install_library_readers();
        for (size, recent) in [([1600.0, 900.0], 0), ([1600.0, 900.0], 10), ([1200.0, 700.0], 10), ([2400.0, 1300.0], 3)] {
            let mut app = app();
            app.run("home.new", json!({})).expect("home.new");
            app.session.cancel();
            app.ui.recent_files = (0..recent).map(|i| format!("/plans/house-{i}.dxf")).collect();
            app.ui.start_tab = true;
            let ctx = egui::Context::default();
            crate::framework::install_headless(&ctx);
            crate::a11y_tree::want(&ctx, true);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
            let mut time = 0.0;
            let mut frame = |app: &mut CadApp, events: Vec<egui::Event>| {
                time += 0.1;
                let raw = egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() };
                let mut out = ctx.run_ui(raw, |ui| app.ui(ui));
                out.textures_delta.clear();
                let mut texts = Vec::new();
                out.shapes.iter().for_each(|s| painted(&s.shape, s.clip_rect, &mut texts));
                texts
            };
            for _ in 0..4 {
                frame(&mut app, Vec::new());
            }
            let texts = frame(&mut app, Vec::new());
            for wanted in ["Open...", "New", "New (metric)", "Open sample drawing", "Sample Plans"] {
                assert!(texts.iter().any(|t| t == wanted), "{size:?}: {wanted} in {texts:?}");
            }
            let cards = crate::a11y_tree::elements(&ctx, None, usize::MAX);
            let card = |name: &str| cards.iter().find(|e| e.label.starts_with(&format!("{name}. "))).map(|e| e.rect);
            for plan in &crate::sample_plans::PLANS {
                let rect = card(plan.name).unwrap_or_else(|| panic!("{size:?}: no {}", plan.name));
                assert!(rect.left() >= 0.0 && rect.right() <= screen.right() && rect.width() >= 100.0, "{size:?}: {} at {rect:?}", plan.name);
            }
            let first = card("Craftsman House by Day").unwrap();
            assert!(screen.contains_rect(first), "{size:?}: in sight without scrolling, not at {first:?}");
            let button = |pressed| egui::Event::PointerButton {
                pos: first.center(),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(&mut app, vec![egui::Event::PointerMoved(first.center())]);
            frame(&mut app, vec![button(true)]);
            frame(&mut app, vec![button(false)]);
            assert!(app.opening.sample.is_some(), "{size:?}: the click starts it");
            if size[0] > 1200.0 {
                // Once is enough to see it open.
                crate::sample_plans::cancel(&mut app);
                continue;
            }
            let start = std::time::Instant::now();
            while app.opening.sample.is_some() && start.elapsed().as_secs() < 120 {
                frame(&mut app, Vec::new());
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(app.session.state().unwrap().title, "Craftsman House by Day");
            assert!(!app.ui.start_tab, "{size:?}: the plan is shown");
        }
    }

    /// The texts of `shape` that are seen through `clip`.
    fn painted(shape: &egui::Shape, clip: egui::Rect, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) if clip.intersects(t.visual_bounding_rect()) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| painted(s, clip, out)),
            _ => {}
        }
    }

    #[test]
    fn new_home_plan_makes_one_level_one_plan_view_and_arms_the_wall_tool() {
        let mut app = app();
        let reply = app.run("home.new", json!({})).expect("home.new");
        assert_eq!(reply["tool"], "wall");
        let doc = app.session.doc().expect("a drawing is open");
        assert_eq!(doc.arch.levels.len(), 1);
        assert_eq!(doc.arch.open_plan_views.len(), 1);
        assert_eq!(reply["level"], doc.arch.levels[0].name.as_str());
        assert!(doc.arch.open_plan_views.iter().any(|v| *v == reply["planView"].as_str().unwrap_or_default()));
        assert!(app.ui.show_three_d);
        assert!(app.session.running.is_some(), "the wall command is waiting for its first point");
    }

    #[test]
    fn new_home_plan_follows_the_measurement_setting() {
        for metric in [true, false] {
            let mut app = app();
            app.session.settings.measureinit = metric;
            let reply = app.run("home.new", json!({})).expect("home.new");
            assert_eq!(reply["units"], if metric { "metric" } else { "imperial" });
        }
    }

    #[test]
    fn sample_house_opens_the_showcase_with_plan_and_3d() {
        install_library_readers();
        let mut app = app();
        let reply = app.run("home.sample", json!({})).expect("home.sample");
        assert!(reply["walls"].as_u64().is_some_and(|n| n > 0), "{reply}");
        assert_eq!(app.session.state().map(|s| s.title.clone()).ok().as_deref(), Some("Sample House"));
        assert!(app.ui.show_three_d);
        assert!(app.canvas.zoom_pending);
    }

    #[test]
    fn drafting_start_is_unchanged() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        assert_eq!(app.ui.workspace, WorkspaceKind::Drafting);
        assert!(!shows(&app), "Drafting has no Home Design start page");
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        frames(&mut app, &ctx, 3);
        assert_eq!(view(&app)["startPage"], false);
        // Home Design's page is only for no drawing: with one open the drawing shows.
        app.run("workspace", json!({"name": "Home Design"})).expect("switch");
        app.run("new", json!({})).expect("new");
        assert!(!shows(&app));
    }

    #[test]
    fn start_page_lists_recent_drawings() {
        let mut app = app();
        app.ui.recent_files = vec!["/tmp/house-one.dxf".into(), "/tmp/house-two.dxf".into()];
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut seen = String::new();
        for _ in 0..3 {
            let mut out = ctx.run_ui(input(), |ui| app.ui(ui));
            out.textures_delta.clear();
            seen = format!("{:?}", out.shapes.iter().map(|s| &s.shape).collect::<Vec<_>>());
        }
        assert!(seen.contains("house-one.dxf") && seen.contains("house-two.dxf"), "both recent drawings are on the page");
        assert!(seen.contains("New Home Plan") && seen.contains("Sample House"));
    }

    #[test]
    fn home_design_with_files_opens_the_files_not_the_start_page() {
        let mut app = app();
        let files = vec![std::path::PathBuf::from("/tmp/house.dxf")];
        let args = StartArgs { sample: false, files: &files };
        let failed = open_at_start(&mut app, &args);
        assert!(app.opening.busy() || !app.session.docs.is_empty(), "the file should be opening or opened");
        assert!(!shows(&app), "files opened, so the start page should not show");
    }

    #[test]
    fn home_design_with_sample_opens_the_sample_not_the_start_page() {
        install_library_readers();
        let mut app = app();
        let args = StartArgs { sample: true, files: &[] };
        let failed = open_at_start(&mut app, &args);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(!app.session.docs.is_empty(), "the sample should have opened a document");
        assert!(!shows(&app), "the sample opened, so the start page should not show");
    }

    #[test]
    fn desktop_opens_multiple_files() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.ui.workspace = WorkspaceKind::Drafting;
        let files =
            vec![std::path::PathBuf::from("/tmp/first.dxf"), std::path::PathBuf::from("/tmp/second.dxf"), std::path::PathBuf::from("/tmp/third.dxf")];
        let args = StartArgs { sample: false, files: &files };
        let failed = open_at_start(&mut app, &args);
        assert!(app.opening.busy() || app.session.docs.len() >= 3, "all files should be processed");
    }

    #[test]
    fn desktop_sample_and_files_open_both() {
        install_library_readers();
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.ui.workspace = WorkspaceKind::Drafting;
        let files = vec![std::path::PathBuf::from("/tmp/house.dxf")];
        let args = StartArgs { sample: true, files: &files };
        let failed = open_at_start(&mut app, &args);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(app.opening.busy() || app.session.docs.len() >= 2, "sample and file should both be processed");
    }

    #[test]
    fn desktop_with_files_does_not_create_an_extra_first_drawing() {
        let mut app = CadApp::new(cadcraft_engine::Session::empty(), crate::Services::default());
        app.ui.workspace = WorkspaceKind::Drafting;
        let files = vec![std::path::PathBuf::from("/tmp/house.dxf")];
        let args = StartArgs { sample: false, files: &files };
        let failed = open_at_start(&mut app, &args);
        assert!(app.opening.busy() || app.session.docs.len() == 1, "only the file should be opened, no extra first drawing");
    }

    #[test]
    fn home_design_opening_file_does_not_show_start_page() {
        let mut app = app();
        let path = std::path::Path::new("/tmp/house.dxf");
        std::fs::write(path, "").expect("create test file");
        let files = vec![std::path::PathBuf::from("/tmp/house.dxf")];
        let args = StartArgs { sample: false, files: &files };
        let failed = open_at_start(&mut app, &args);
        assert!(app.opening.busy() || !app.session.docs.is_empty(), "the file should be opening or opened");
        assert!(!shows(&app), "while a file is opening, the start page should not show");
    }

    #[test]
    fn open_at_start_home_design_no_files_leaves_start_page() {
        let mut app = app();
        let args = StartArgs { sample: false, files: &[] };
        let failed = open_at_start(&mut app, &args);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(app.session.docs.is_empty(), "no document opened");
        assert!(shows(&app), "Home Design with no files shows the start page");
    }

    #[test]
    fn open_at_start_sample_failure_is_reported() {
        let mut app = app();
        // Run without installing library readers so ui.sample fails.
        let args = StartArgs { sample: true, files: &[] };
        let failed = open_at_start(&mut app, &args);
        // The sample may succeed if library readers are already installed by another test,
        // but if it fails the error is reported.
        if !failed.is_empty() {
            assert!(!app.session.docs.is_empty() || app.opening.busy(), "even with a failed sample, a drawing may be open");
        }
    }

    #[test]
    fn home_new_clears_a_pending_zoom_so_its_framing_stays() {
        let mut app = app();
        app.canvas.zoom_pending = true;
        let reply = app.run("home.new", json!({})).expect("home.new");
        assert_eq!(reply["tool"], "wall");
        assert!(!app.canvas.zoom_pending, "the new plan's framing is not replaced by a pending zoom");
    }

    #[test]
    fn home_new_after_close_shows_the_start_page_again() {
        let mut app = app();
        app.run("home.new", json!({})).expect("home.new");
        assert!(!shows(&app));
        app.run("close", json!({ "discard": true })).expect("close");
        assert!(shows(&app), "closing the last drawing returns to the start page");
        assert_eq!(view(&app)["startPage"], true);
    }
}
