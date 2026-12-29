//! The sample plans that come with the program: the houses of `docs/arch3d/samples`, on the Home Design start page
//! and in File > Sample Plans. `home.sampleplan {"name"}` opens one as a new drawing without a file.
//!
//! The scripts are the only source: `build.rs` packs them as they are in the repository, and picking a plan runs
//! them. On a computer that happens beside the window; the web build has no threads and does it at once.
//!
//! Most of what stands in the rooms and gardens is in the package [`PACK`], which is not part of the program. A plan
//! lists it, with its address, size and checksum from `docs/arch3d/samples/pack.json` alone; so the window asks for it
//! as it does for any other drawing ([`crate::catalogs`]), and shows stand-ins until it is there.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use cadcraft_engine::Session;
use cadcraft_engine::doc::Drawing;
use cadcraft_geom::Bounds2;
use egui::{Align2, FontId, RichText, Sense, vec2};
use serde_json::{Value, json};

use crate::CadApp;
use crate::theme::Tokens;

/// The window File > Sample Plans opens.
pub const DIALOG: &str = "sampleplans";
/// The package the plans take their models, materials and skies from: what its item ids start with.
const PACK: &str = "arch3d-samples:";

/// A house in one light.
pub struct SamplePlan {
    /// What `home.sampleplan` calls it.
    pub id: &'static str,
    /// The house, which day and dusk share.
    pub house: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Its scripts, in the order they run.
    parts: &'static [&'static str],
    /// A small JPEG of its render.
    picture: &'static [u8],
}

pub static PLANS: [SamplePlan; 5] = [
    SamplePlan {
        id: "craftsman-day",
        house: "Craftsman house",
        name: "Craftsman House by Day",
        about: "A deep porch on stone piers, a shed dormer and a garden",
        parts: &["craftsman/house", "craftsman/day"],
        picture: include_bytes!("../../../docs/arch3d/samples/thumbs/craftsman-day.jpg"),
    },
    SamplePlan {
        id: "craftsman-dusk",
        house: "Craftsman house",
        name: "Craftsman House at Dusk",
        about: "The same house after sunset, with its lamps lit",
        parts: &["craftsman/house", "craftsman/dusk"],
        picture: include_bytes!("../../../docs/arch3d/samples/thumbs/craftsman-dusk.jpg"),
    },
    SamplePlan {
        id: "modern-day",
        house: "Modern house",
        name: "Modern House by Day",
        about: "Two storeys in concrete and timber under flat roofs",
        parts: &["modern/house", "modern/day"],
        picture: include_bytes!("../../../docs/arch3d/samples/thumbs/modern-day.jpg"),
    },
    SamplePlan {
        id: "modern-dusk",
        house: "Modern house",
        name: "Modern House at Dusk",
        about: "The same house at the blue hour, lit from inside",
        parts: &["modern/house", "modern/dusk"],
        picture: include_bytes!("../../../docs/arch3d/samples/thumbs/modern-dusk.jpg"),
    },
    SamplePlan {
        id: "kitchen",
        house: "Kitchen",
        name: "Kitchen",
        about: "One room with cabinets, an island and a dining corner",
        parts: &["kitchen/kitchen"],
        picture: include_bytes!("../../../docs/arch3d/samples/thumbs/kitchen.jpg"),
    },
];

/// The scripts by name, and what the drawing is told of the package as `pack`.
static SCRIPTS: LazyLock<Result<BTreeMap<String, Value>, String>> = LazyLock::new(|| {
    let packed = include_bytes!(concat!(env!("OUT_DIR"), "/sample_plans.bin"));
    let text = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, 16 << 20).map_err(|e| format!("the sample plans: {e}"))?;
    serde_json::from_slice(&text).map_err(|e| format!("the sample plans: {e}"))
});

/// The plan called `id`.
pub fn plan(id: &str) -> Option<&'static SamplePlan> {
    PLANS.iter().find(|p| p.id == id)
}

/// The commands of `plan`, in order, each with its parameters.
pub fn steps(plan: &SamplePlan) -> Result<Vec<(String, Value)>, String> {
    let scripts = SCRIPTS.as_ref().map_err(Clone::clone)?;
    let mut out = Vec::new();
    for part in plan.parts {
        let list = scripts.get(*part).and_then(Value::as_array).ok_or_else(|| format!("the sample plans have no script `{part}`"))?;
        for step in list {
            let cmd = step.get("cmd").and_then(Value::as_str).ok_or_else(|| format!("a step of `{part}` has no command"))?;
            out.push((cmd.to_owned(), step.get("params").cloned().unwrap_or_else(|| json!({}))));
        }
    }
    Ok(out)
}

/// The items of the package that `v` names.
fn pack_items<'a>(v: &'a Value, out: &mut BTreeSet<&'a str>) {
    match v {
        Value::String(s) if s.starts_with(PACK) => {
            out.insert(s);
        }
        Value::Array(list) => list.iter().for_each(|v| pack_items(v, out)),
        Value::Object(o) => o.values().for_each(|v| pack_items(v, out)),
        _ => {}
    }
}

/// What `library.pack` is to be told for `steps`: the package, and those of its items that they use. A saved plan names
/// the package and does not hold its 460 MB.
fn pack_entry(steps: &[(String, Value)]) -> Result<Value, String> {
    let mut used = BTreeSet::new();
    steps.iter().for_each(|(_, params)| pack_items(params, &mut used));
    let mut entry =
        SCRIPTS.as_ref().map_err(Clone::clone)?.get("pack").map(|list| list[0]["params"].clone()).ok_or("the sample plans have no package")?;
    let items = entry.get_mut("items").and_then(Value::as_object_mut).ok_or("the package of the sample plans has no items")?;
    items.retain(|id, _| used.contains(id.as_str()));
    Ok(entry)
}

/// A plan as a drawing.
pub struct Built {
    pub drawing: Drawing,
    /// How many items of the package it shows stand-ins of.
    pub missing: usize,
}

/// Run the commands of `plan` in a drawing of its own. `tell` hears how many of how many are done, and stops the work
/// with `false`; a stopped plan is `None`.
pub fn build(plan: &SamplePlan, tell: &mut dyn FnMut(usize, usize) -> bool) -> Result<Option<Built>, String> {
    let steps = steps(plan)?;
    let mut s = Session::empty();
    s.new_drawing(true);
    s.set_views_deferred(true);
    // First, so that a program without the package knows what to put in place of its items.
    s.execute("library.pack", &pack_entry(&steps)?).map_err(|e| e.to_string())?;
    s.library.sync_io();
    for (i, (cmd, params)) in steps.iter().enumerate() {
        if i % 32 == 0 && !tell(i, steps.len()) {
            return Ok(None);
        }
        s.execute(cmd, params).map_err(|e| format!("{cmd}: {e}"))?;
    }
    s.set_views_deferred(false);
    let state = s.docs.drain(..).next().ok_or("the plan made no drawing")?;
    cadcraft_arch3d::furnishing::find_outlines(&state.doc.arch);
    let missing = state.doc.arch.stand_ins().len();
    Ok(Some(Built { drawing: (*state.doc).clone(), missing }))
}

/// Show `built` as a new drawing without a file: Save asks for a name.
fn show_built(app: &mut CadApp, plan: &SamplePlan, built: Built) -> Value {
    app.session.open_drawing(built.drawing, crate::i18n::t(plan.name), None);
    app.ui.start_tab = false;
    app.canvas.zoom_pending = false;
    // The house, not the whole garden.
    let walls = app.session.doc().map(|d| Bounds2::from_points(d.arch.walls.iter().flat_map(|w| [w.start, w.end])));
    app.canvas.frame_pending = walls.ok().filter(|b| !b.is_empty());
    if !app.ui.show_three_d {
        let _ = app.run("ui.show3d", json!({"on": true}));
    }
    let walls = app.session.doc().map_or(0, |d| d.arch.walls.len());
    json!({ "name": plan.id, "walls": walls, "missing": built.missing })
}

/// A plan being built beside the window.
#[cfg(not(target_arch = "wasm32"))]
pub struct Job {
    plan: &'static SamplePlan,
    rx: std::sync::mpsc::Receiver<Result<Option<Built>, String>>,
    /// How many commands ran, and how many there are.
    done: std::sync::Arc<[std::sync::atomic::AtomicUsize; 2]>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Job {
    fn start(plan: &'static SamplePlan) -> Result<Job, String> {
        use std::sync::atomic::Ordering::Relaxed;
        let (tx, rx) = std::sync::mpsc::channel();
        let job = Job { plan, rx, done: Default::default(), stop: Default::default() };
        let (done, stop) = (job.done.clone(), job.stop.clone());
        let work = move || {
            let _ = tx.send(build(plan, &mut |i, n| {
                done[0].store(i, Relaxed);
                done[1].store(n, Relaxed);
                !stop.load(Relaxed)
            }));
        };
        std::thread::Builder::new().name("cadcraft-sample".into()).spawn(work).map_err(|e| e.to_string())?;
        Ok(job)
    }

    /// How much of it is done, 0 to 1.
    fn fraction(&self) -> f32 {
        let [i, n] = [0, 1].map(|k| self.done[k].load(std::sync::atomic::Ordering::Relaxed));
        i as f32 / n.max(1) as f32
    }
}

/// `home.sampleplan {"name", "wait"?}`: open a sample plan as a new drawing. With `wait` the reply comes when it is open.
pub fn home_sample_plan(app: &mut CadApp, params: &Value) -> Result<Value, String> {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let plan = plan(name).ok_or_else(|| {
        let names: Vec<&str> = PLANS.iter().map(|p| p.id).collect();
        format!("home.sampleplan: `name` must be one of {}", names.join(", "))
    })?;
    #[cfg(not(target_arch = "wasm32"))]
    if params.get("wait").and_then(Value::as_bool) != Some(true) {
        cancel(app);
        app.opening.sample = Some(Job::start(plan)?);
        return Ok(json!({ "name": plan.id, "opening": true }));
    }
    let built = build(plan, &mut |_, _| true)?.ok_or("stopped")?;
    Ok(show_built(app, plan, built))
}

/// Stop the plan being built, if there is one.
#[cfg(not(target_arch = "wasm32"))]
pub fn cancel(app: &mut CadApp) -> bool {
    let Some(job) = app.opening.sample.take() else { return false };
    job.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let note = crate::tf!("Open cancelled: {file}", file = crate::i18n::t(job.plan.name));
    app.session.echo(note.clone());
    app.set_status(note);
    true
}

/// Open the plan that was built since the last frame, or show how far it is.
#[cfg(not(target_arch = "wasm32"))]
pub fn tick(app: &mut CadApp, ctx: &egui::Context) {
    use std::sync::mpsc::TryRecvError;
    let Some(job) = &app.opening.sample else { return };
    let plan = job.plan;
    let result = match job.rx.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Disconnected) => Some(Err("it stopped before it was done".to_owned())),
        Err(TryRecvError::Empty) => None,
    };
    if !matches!(result, Some(Ok(None) | Err(_))) {
        // In the frame a plan comes in too: this frame still shows the page before it, and the plan shows in the next.
        let label = crate::tf!("Opening {name}...", name = crate::i18n::t(plan.name));
        ctx.request_repaint_after(std::time::Duration::from_millis(if result.is_some() { 0 } else { 50 }));
        if crate::opening::card(ctx, &label, crate::tl!("Building the house"), Some(job.fraction())).is_some() {
            cancel(app);
            return;
        }
    }
    let Some(result) = result else { return };
    app.opening.sample = None;
    match result {
        Ok(Some(built)) => {
            show_built(app, plan, built);
        }
        Ok(None) => {}
        Err(e) => {
            let e = format!("{}: {e}", plan.name);
            app.session.echo(e.clone());
            app.set_status(e);
        }
    }
}

/// The picture of `plan`, made a texture the first time.
fn picture(ctx: &egui::Context, plan: &SamplePlan) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("sample plan picture", plan.id));
    if let Some(kept) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(kept);
    }
    let img = cadcraft_io::image_read::read_image(plan.picture, 512).ok()?;
    let pixels = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.rgba);
    let texture = ctx.load_texture(format!("sample-{}", plan.id), pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// Width of a card, and the height of its picture.
const CARD: f32 = 232.0;
const PICTURE: f32 = 130.5;

/// One plan: its picture, name and line, all of it a button.
fn card(ui: &mut egui::Ui, plan: &SamplePlan) -> egui::Response {
    let t = Tokens::get();
    let (name, about) = (crate::i18n::t(plan.name), crate::i18n::t(plan.about));
    let line = ui.painter().layout(about.to_owned(), crate::theme::small(), t.text_dim, CARD - 20.0);
    let (rect, response) = ui.allocate_exact_size(vec2(CARD, PICTURE + 34.0 + line.size().y + 10.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), format!("{name}. {about}")));
    if ui.is_rect_visible(rect) {
        let lit = response.hovered() || response.has_focus();
        let p = ui.painter();
        p.rect_filled(rect, 4.0, if lit { t.control_hover } else { t.panel });
        let frame = egui::Rect::from_min_size(rect.min, vec2(CARD, PICTURE));
        if let Some(texture) = picture(ui.ctx(), plan) {
            p.image(texture.id(), frame, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        p.text(frame.left_bottom() + vec2(10.0, 18.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), t.text);
        p.galley(frame.left_bottom() + vec2(10.0, 32.0), line, t.text_dim);
        let edge = if lit { egui::Stroke::new(2.0, t.accent) } else { egui::Stroke::new(1.0, t.border) };
        p.rect_stroke(rect, 4.0, edge, egui::StrokeKind::Inside);
    }
    response
}

/// The plans by house, as many beside each other as fit. The one that was picked.
pub fn cards(ui: &mut egui::Ui) -> Option<&'static SamplePlan> {
    let t = Tokens::get();
    let mut picked = None;
    for (i, first) in PLANS.iter().enumerate() {
        if i.checked_sub(1).and_then(|k| PLANS.get(k)).is_some_and(|before| before.house == first.house) {
            continue;
        }
        ui.label(RichText::new(crate::i18n::t(first.house)).color(t.text));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for plan in PLANS.iter().filter(|p| p.house == first.house) {
                if card(ui, plan).clicked() {
                    picked = Some(plan);
                }
            }
        });
        ui.add_space(12.0);
    }
    picked
}

/// The plans in a few short rows, for a page that shows more than these: a small picture and the name; what it is about on
/// hover. The one that was picked.
pub fn small_cards(ui: &mut egui::Ui) -> Option<&'static SamplePlan> {
    const GAP: f32 = 12.0;
    let room = ui.available_width();
    let fit = |least: f32| ((room + GAP) / (least + GAP)).floor().clamp(1.0, PLANS.len() as f32);
    // Smaller ones where only one would fit.
    let beside = if fit(136.0) > 1.0 { fit(136.0) } else { fit(100.0) };
    let width = ((room - GAP * (beside - 1.0)) / beside).clamp(60.0, 200.0);
    let mut picked = None;
    for row in PLANS.chunks(beside as usize) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for plan in row {
                if small_card(ui, plan, width).clicked() {
                    picked = Some(plan);
                }
            }
        });
        ui.add_space(GAP - ui.spacing().item_spacing.y);
    }
    picked
}

fn small_card(ui: &mut egui::Ui, plan: &SamplePlan, width: f32) -> egui::Response {
    let t = Tokens::get();
    let (name, about) = (crate::i18n::t(plan.name), crate::i18n::t(plan.about));
    let line = ui.painter().layout(name.to_owned(), crate::theme::small(), t.text, width - 12.0);
    let picture_height = width * PICTURE / CARD;
    // Two lines for every name, so that the cards of a row are alike.
    let two = 2.0 * ui.text_style_height(&egui::TextStyle::Small);
    let (rect, response) = ui.allocate_exact_size(vec2(width, picture_height + line.size().y.max(two) + 10.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), format!("{name}. {about}")));
    if ui.is_rect_visible(rect) {
        let lit = response.hovered() || response.has_focus();
        let p = ui.painter();
        p.rect_filled(rect, 4.0, if lit { t.control_hover } else { t.panel });
        let frame = egui::Rect::from_min_size(rect.min, vec2(width, picture_height));
        if let Some(texture) = picture(ui.ctx(), plan) {
            p.image(texture.id(), frame, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        p.galley(frame.left_bottom() + vec2(6.0, 5.0), line, t.text);
        let edge = if lit { egui::Stroke::new(2.0, t.accent) } else { egui::Stroke::new(1.0, t.border) };
        p.rect_stroke(rect, 4.0, edge, egui::StrokeKind::Inside);
    }
    response.on_hover_text(about)
}

/// Open `plan` as a click on its card does.
pub fn open_picked(app: &mut CadApp, plan: &SamplePlan) {
    if let Err(error) = app.run("home.sampleplan", json!({"name": plan.id})) {
        app.set_status(error);
    }
}

/// The Sample Plans window.
pub fn dialog(app: &mut CadApp, ctx: &egui::Context, open: &mut bool) {
    let mut picked = None;
    let size = vec2(2.0 * CARD + 48.0, (ctx.content_rect().height() - 120.0).clamp(240.0, 760.0));
    let window = egui::Window::new(crate::tl!("Sample Plans")).id(egui::Id::unique("Sample Plans")).open(open).default_size(size).resizable(true);
    window.show(ctx, |ui| {
        ui.label(crate::tl!("A sample opens as a new drawing of your own."));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| picked = cards(ui));
    });
    if crate::framework::escape_pressed(ctx) {
        *open = false;
    }
    if let Some(plan) = picked {
        *open = false;
        open_picked(app, plan);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words that a house is being built are there in every frame that still shows the page before it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_card_stays_until_the_plan_is_shown() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = CadApp::new(Session::empty(), crate::Services::default());
        app.opening.sample = Some(Job { plan: &PLANS[0], rx, done: Default::default(), stop: Default::default() });
        let ctx = egui::Context::default();
        let shown = |app: &mut CadApp| {
            let before = app.session.docs.len();
            let mut card = false;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                tick(app, ui.ctx());
                card = ui.ctx().memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.id == egui::Id::unique("cc_opening")));
            });
            out.textures_delta.clear();
            (card, app.session.docs.len() - before)
        };
        assert_eq!(shown(&mut app), (true, 0));
        let built = Built { drawing: cadcraft_doc::Drawing::default(), missing: 0 };
        tx.send(Ok(Some(built))).unwrap();
        // The plan came in after this frame drew its page.
        assert_eq!(shown(&mut app), (true, 1));
        assert!(app.opening.sample.is_none());
    }

    /// Without the package, which no test has, each plan is a house to look at, in a new drawing that was never saved
    /// and has nothing to undo.
    #[test]
    fn every_sample_plan_opens_as_an_unsaved_drawing_without_the_package() {
        crate::start_page::install_library_readers();
        for plan in &PLANS {
            let mut app = CadApp::new(Session::empty(), crate::Services::default());
            app.start_first_run();
            let reply = app.run("home.sampleplan", json!({"name": plan.id, "wait": true})).unwrap_or_else(|e| panic!("{}: {e}", plan.id));
            assert!(reply["walls"].as_u64().is_some_and(|n| n >= 4) && reply["missing"].as_u64().is_some_and(|n| n > 0), "{reply}");
            let state = app.session.state().expect("a drawing is open");
            assert!(state.path.is_none() && state.undo.is_empty(), "{}: new, with nothing to undo", plan.id);
            assert_eq!(state.title, plan.name);
            assert!(state.doc.arch.active_camera.is_some() && app.ui.show_three_d);
            let arch = &app.session.doc().expect("open").arch;
            let pack = arch.pack("arch3d-samples").expect("the plan lists its package");
            let page: Value = serde_json::from_str(include_str!("../../../docs/arch3d/samples/pack.json")).expect("pack.json");
            let page = &page[0]["params"];
            assert_eq!(
                (json!(pack.address), json!(pack.bytes), json!(pack.sha256)),
                (page["address"].clone(), page["bytes"].clone(), page["sha256"].clone())
            );
            assert!(pack.check().is_ok() && pack.leave_out);
            let look = arch.cameras.iter().find_map(|c| c.look.clone()).expect("a camera with a look");
            let mut shown = look.clone();
            arch.suit_missing_sky(&mut shown);
            let auto = cadcraft_engine::doc::arch::ExposureSetting::Auto;
            assert!(look.exposure != auto && shown.exposure == auto, "the exposure waits for the sky it was set for");
            let walls = app.canvas.frame_pending.expect("the plan will show the house");
            let ctx = egui::Context::default();
            crate::framework::install_headless(&ctx);
            for _ in 0..2 {
                let input =
                    egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
                ctx.run_ui(input, |ui| app.ui(ui)).textures_delta.clear();
            }
            let (view, rect) = (app.session.state().expect("open").view(), app.canvas.rect.expect("a plan"));
            let shown = view.height * f64::from(rect.aspect_ratio());
            assert!(app.canvas.frame_pending.is_none() && view.center.dist(walls.center()) < 1e-6);
            assert!(view.height > walls.height() && shown > walls.width(), "{}: {view:?}", plan.id);
            assert!(view.height < 2.0 * walls.height() || shown < 2.0 * walls.width(), "{}: {view:?}", plan.id);
        }
    }

    /// The camera of each plan holds the settings its picture was made with, as the table of the README gives them.
    #[test]
    fn the_cameras_hold_the_picture_settings_of_the_readme() {
        let readme = include_str!("../../../docs/arch3d/samples/README.md");
        for plan in &PLANS {
            let files = plan.parts.iter().map(|p| format!("`{p}.json`")).collect::<Vec<_>>().join(", ");
            let row = readme.lines().map(|l| l.split('|').map(str::trim).collect::<Vec<_>>()).find(|r| r.len() > 7 && r[2] == files);
            let row = row.unwrap_or_else(|| panic!("{files} is not in the table"));
            let steps = steps(plan).expect("the scripts are fine");
            let cameras: Vec<&Value> = steps.iter().filter(|(cmd, _)| cmd == "camera").map(|(_, p)| p).collect();
            assert_eq!(cameras.len(), 1, "{}", plan.id);
            let c = cameras[0];
            assert_eq!(row[3], format!("{} x {}", c["size"][0], c["size"][1]), "{}", plan.id);
            assert_eq!([row[4], row[5]], [c["spp"].to_string(), c["bounces"].to_string()], "{}", plan.id);
            assert_eq!(Some(row[6]), c["denoise"].as_str(), "{}", plan.id);
        }
    }

    /// A click on a card builds the plan beside the window, and a stopped one never opens.
    #[test]
    fn a_plan_is_built_beside_the_window_and_can_be_stopped() {
        crate::start_page::install_library_readers();
        let mut app = CadApp::new(Session::empty(), crate::Services::default());
        app.start_first_run();
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let input = || egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 900.0))), ..Default::default() };
        app.run("home.sampleplan", json!({"name": "kitchen"})).expect("starts");
        assert!(app.opening.sample.is_some() && app.session.docs.is_empty());
        assert!(crate::start_page::shows(&app), "the page stays until the house is there");
        assert!(cancel(&mut app) && !cancel(&mut app));
        ctx.run_ui(input(), |ui| app.ui(ui)).textures_delta.clear();
        assert!(app.session.docs.is_empty(), "a stopped plan does not open");
        app.run("home.sampleplan", json!({"name": "kitchen"})).expect("starts");
        let start = std::time::Instant::now();
        while app.opening.sample.is_some() && start.elapsed().as_secs() < 120 {
            ctx.run_ui(input(), |ui| app.ui(ui)).textures_delta.clear();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.session.docs.len(), 1);
        assert!(app.run("home.sampleplan", json!({"name": "castle"})).is_err_and(|e| e.contains("craftsman-day")), "the names are said");
    }

    #[test]
    fn the_file_menu_opens_the_window_with_every_plan_in_it() {
        let mut app = CadApp::new(Session::empty(), crate::Services::default());
        let file = crate::menus::tree(&app).into_iter().find(|(name, _)| name == "File").expect("the File menu").1;
        assert!(file.iter().any(|e| matches!(e, crate::menus::Entry::Item { id, .. } if id == "ui.dialog.sampleplans")));
        app.start("ui.dialog.sampleplans");
        assert_eq!(app.ui.dialog.as_deref(), Some(DIALOG));
        let ctx = egui::Context::default();
        let mut seen = String::new();
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 1000.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| crate::dialogs::show(&mut app, ui.ctx()));
            out.textures_delta.clear();
            seen = format!("{:?}", out.shapes.iter().map(|s| &s.shape).collect::<Vec<_>>());
        }
        for plan in &PLANS {
            assert!(seen.contains(plan.name), "{} is in the window", plan.name);
        }
    }
}
